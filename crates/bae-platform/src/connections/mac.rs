//! macOS generic passwords in the user's login keychain.
use super::{Error, Keys, SystemKeys};
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2_foundation::{NSData, NSDictionary, NSString, ns_string};
use std::ffi::c_void;
use std::ptr;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecClass: *const NSString;
    static kSecClassGenericPassword: *const NSString;
    static kSecAttrAccount: *const NSString;
    static kSecAttrService: *const NSString;
    static kSecValueData: *const NSString;
    static kSecReturnData: *const NSString;
    fn SecItemAdd(query: *const c_void, result: *mut *mut c_void) -> i32;
    fn SecItemCopyMatching(query: *const c_void, result: *mut *mut NSData) -> i32;
    fn SecItemDelete(query: *const c_void) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: *const NSObject;
}

type Query = NSDictionary<NSString, NSObject>;

fn query(id: &str, extra: Option<(&NSString, &NSObject)>) -> Retained<Query> {
    let id = NSString::from_str(id);
    // SAFETY: Security exports these constants as immortal CFStrings,
    // toll-free bridged to NSString. The dictionary retains its objects.
    unsafe {
        let keys = [&*kSecClass, &*kSecAttrService, &*kSecAttrAccount];
        let values: [&NSObject; 3] = [
            &*kSecClassGenericPassword,
            ns_string!("studio.rimlight.bae.teams"),
            &id,
        ];
        match extra {
            Some((k, v)) => Query::from_slices(
                &[keys[0], keys[1], keys[2], k],
                &[values[0], values[1], values[2], v],
            ),
            None => Query::from_slices(&keys, &values),
        }
    }
}

// Time only a live Security read. DNS, TLS and pending jobs must not
// cause a Keychain prompt. Never hold the lock over a blocking OS call.
#[derive(Default)]
struct Reads(std::sync::Mutex<Vec<std::time::Instant>>);

static READS: Reads = Reads(std::sync::Mutex::new(Vec::new()));

impl Reads {
    fn during(&self, start: std::time::Instant, read: impl FnOnce() -> i32) -> i32 {
        self.0.lock().unwrap().push(start);
        let status = read();
        let mut active = self.0.lock().unwrap();
        if let Some(i) = active.iter().position(|t| *t == start) {
            active.swap_remove(i);
        }
        status
    }

    fn waiting(&self, now: std::time::Instant) -> bool {
        self.0.lock().unwrap().iter().any(|start| {
            now.saturating_duration_since(*start) > std::time::Duration::from_millis(500)
        })
    }
}

pub fn keychain_waiting() -> bool {
    READS.waiting(std::time::Instant::now())
}

impl Keys for SystemKeys {
    fn insert(&self, id: &str, secret: &[u8]) -> Result<(), Error> {
        let data = NSData::with_bytes(secret);
        // SAFETY: kSecValueData is a CFString. The dictionary is alive
        // throughout the call and we request no result.
        let status = unsafe {
            let q = query(id, Some((&*kSecValueData, &data)));
            SecItemAdd(Retained::as_ptr(&q).cast(), ptr::null_mut())
        };
        if status == 0 {
            Ok(())
        } else {
            Err(Error::Keychain)
        }
    }
    fn read(&self, id: &str) -> Result<Vec<u8>, Error> {
        let mut data = ptr::null_mut();
        // SAFETY: kSecReturnData is the only return flag and the match
        // limit defaults to one. The copied CFData is owned on success.
        unsafe {
            let q = query(id, Some((&*kSecReturnData, &*kCFBooleanTrue)));
            let status = READS.during(std::time::Instant::now(), || {
                SecItemCopyMatching(Retained::as_ptr(&q).cast(), &mut data)
            });
            match status {
                0 => {}
                -25300 => return Err(Error::Missing),
                _ => return Err(Error::Keychain),
            }
            Retained::from_raw(data)
                .map(|d| d.to_vec())
                .ok_or(Error::Keychain)
        }
    }
    fn delete(&self, id: &str) -> Result<(), Error> {
        let q = query(id, None);
        // SAFETY: q is a live CFDictionary with a specific service and account.
        match unsafe { SecItemDelete(Retained::as_ptr(&q).cast()) } {
            0 | -25300 => Ok(()), // errSecItemNotFound is already gone.
            _ => Err(Error::Keychain),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn only_a_slow_pending_keychain_read_changes_the_connection_label() {
        let reads = Reads::default();
        let start = Instant::now();
        let later = start + Duration::from_millis(501);
        assert!(!reads.waiting(later));
        let result = reads.during(start, || {
            assert!(!reads.waiting(start + Duration::from_millis(500)));
            assert!(reads.waiting(later));
            reads.during(later, || {
                assert!(reads.waiting(later));
                0
            });
            assert!(reads.waiting(later));
            -1
        });
        assert_eq!(result, -1);
        assert!(!reads.waiting(later));
    }
}
