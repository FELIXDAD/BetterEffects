//! Store a static translation table with one pointer per pair. English
//! strings are also used as keys throughout the UI. Keep those references,
//! but concatenate the translations and store their end offsets.
type Pair = (&'static str, &'static str);

/// Compile-time storage for the packed! macro.
#[doc(hidden)]
pub struct Storage<const N: usize, const BYTES: usize> {
    keys: [&'static str; N],
    ends: [u32; N],
    text: [u8; BYTES],
}

#[doc(hidden)]
pub const fn bytes(pairs: &[Pair]) -> usize {
    let mut total = 0;
    let mut i = 0;
    while i < pairs.len() {
        total += pairs[i].1.len();
        i += 1;
    }
    total
}

impl<const N: usize, const BYTES: usize> Storage<N, BYTES> {
    pub const fn pack(pairs: &[Pair]) -> Self {
        assert!(pairs.len() == N && BYTES <= u32::MAX as usize);
        let mut table = Self {
            keys: [""; N],
            ends: [0; N],
            text: [0; BYTES],
        };
        let mut i = 0;
        let mut offset = 0;
        while i < N {
            let (key, translation) = pairs[i];
            table.keys[i] = key;
            let end = offset + translation.len();
            let (_, rest) = table.text.split_at_mut(offset);
            rest.split_at_mut(translation.len())
                .0
                .copy_from_slice(translation.as_bytes());
            table.ends[i] = end as u32;
            offset = end;
            i += 1;
        }
        assert!(offset == BYTES);
        table
    }

    pub const fn table(&'static self) -> Table {
        Table {
            keys: &self.keys,
            ends: &self.ends,
            text: match std::str::from_utf8(&self.text) {
                Ok(text) => text,
                Err(_) => panic!("invalid translation table"),
            },
        }
    }
}

/// A view shared by tables of all sizes. The backing strings live in the binary.
pub struct Table {
    keys: &'static [&'static str],
    ends: &'static [u32],
    text: &'static str,
}

impl Table {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Pair> + use<> {
        let text = self.text;
        let mut start = 0;
        self.keys.iter().zip(self.ends).map(move |(&key, &end)| {
            let end = end as usize;
            let translation = &text[start..end];
            start = end;
            (key, translation)
        })
    }

    /// Register in source order, preserving the usual override rules.
    #[inline(never)]
    pub fn register(&self) {
        crate::tables().write().unwrap().extend(self.iter());
    }
}

/// Pack pairs at compile time. The original slice is only used during const
/// evaluation. No allocation, UTF-8 conversion or decompression at startup.
#[macro_export]
macro_rules! packed {
    ($pairs:expr) => {{
        const SOURCE: &[(&str, &str)] = $pairs;
        const STORAGE: &$crate::packed::Storage<
            { SOURCE.len() },
            { $crate::packed::bytes(SOURCE) },
        > = &$crate::packed::Storage::pack(SOURCE);
        const TABLE: $crate::packed::Table = STORAGE.table();
        &TABLE
    }};
}
