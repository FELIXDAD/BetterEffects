use std::path::PathBuf;
#[derive(Debug)]
pub struct Invitation {
    pub project: String,
    pub addresses: Vec<String>,
}
impl Invitation {
    pub fn parse(_: &str) -> Option<Self> {
        None
    }
    pub fn web_link(&self) -> String {
        String::new()
    }
}
pub fn incoming(_: &[PathBuf]) -> Option<Option<Invitation>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fragment() -> String {
        format!(
            "v=1&project=film&fp={}&ticket={}&via=192.168.1.4:7341,100.64.1.4:7341,studio.test:443",
            "a".repeat(64),
            "f".repeat(64)
        )
    }

    #[test]
    fn invitation_never_places_a_ticket_before_the_fragment() {
        let link = format!("https://rimlight.studio/join#{}", fragment());
        let Some(value) = Invitation::parse(&link) else {
            panic!("unrecognized invitation")
        };
        assert!(value.web_link() == link);
        assert!(value.addresses.len() == 3 && value.project == "film");
        let from_app = Invitation::parse(&format!("bae://join#{}", fragment())).unwrap();
        assert!(from_app.web_link() == link);
        assert!(!format!("{from_app:?}").contains("studio.test"));
        assert!(!format!("{from_app:?}").contains(&"f".repeat(64)));
    }

    #[test]
    fn rejects_extra_fields_address_confusion_and_multiple_launch_arguments() {
        let good = format!("bae://join#{}", fragment());
        assert!(Invitation::parse(&good).is_some());
        for malformed in [
            good.replace("bae://join#", "https://rimlight.studio.fake/join#"),
            good.replace("bae://join#", "https://rimlight.studio/join?"),
            good.replace("bae://join#", "bae://join?"),
            good.replace("film", "../film"),
            good.replace("film", &"x".repeat(65)),
            good.replace("film", "film&project=extra"),
            good.replace("v=1", "v=2"),
            good.replace("ticket=", "ticket=g"),
            good.replace("fp=", "fp=%"),
            good.replace("studio.test:443", "studio.test:0"),
            good.replace("studio.test:443", "test@host:80"),
            good.replace("studio.test:443", "studio.test:443/path"),
            good.replace("studio.test:443", "studio.test:443,host:443"),
            good.replace("studio.test:443", "192.168.1.4:7341"),
            good.replace("studio.test:443", "127.0.0.1:22"),
            good.replace("studio.test:443", "[::ffff:127.0.0.1]:22"),
            good.replace("studio.test:443", "169.254.169.254:80"),
            good.replace("studio.test:443", "0x7f000001:80"),
            format!("{good}&token=hidden"),
            format!("{good}#another"),
            format!("{good}\n"),
            format!("{good}{}", "x".repeat(2048)),
        ] {
            assert!(Invitation::parse(&malformed).is_none())
        }
        assert!(matches!(
            incoming(&[PathBuf::from(&good), PathBuf::from("extra.bae")]),
            Some(None)
        ));
        assert!(matches!(incoming(&[PathBuf::from("ordinary.bae")]), None));
    }
}
