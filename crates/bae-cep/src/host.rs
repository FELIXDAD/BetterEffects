//! What a panel asks the host about, in the shapes CEP 12 answers with:
//! `getHostEnvironment()` (with the app's skin, which follows the UI theme),
//! `getSystemPath()`, `getExtensions()`, `getCurrentApiVersion()`.

use std::path::Path;

use serde_json::{Value, json};

use crate::manifest::{Bundle, Extension, UiKind};

/// The CEP runtime After Effects 26 ships (`getCurrentApiVersion`, the
/// `com.adobe.CSXS.12` settings).
pub const CEP_VERSION: (u32, u32, u32) = (12, 0, 1);

/// Settings folders identify a major or minor release. Use the measured
/// AE patch when it matches, and respect an explicit patch (including 0).
pub fn app_version(selected: &str) -> String {
    const DEFAULT: &str = "26.2.1";
    if selected.is_empty() || selected == "26" || selected == "26.2" {
        return DEFAULT.to_owned();
    }
    let mut parts = [0u16; 3];
    for (i, part) in selected.split('.').enumerate() {
        let (Some(slot), Ok(value)) = (parts.get_mut(i), part.parse()) else {
            return DEFAULT.to_owned();
        };
        *slot = value;
    }
    let [major, minor, micro] = parts;
    if major == 0 {
        return DEFAULT.to_owned();
    }
    format!("{major}.{minor}.{micro}")
}

/// The app's look, for `appSkinInfo` (sRGB, 0–255).
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    pub panel_background: [u8; 3],
    pub app_bar_background: [u8; 3],
    pub highlight: [u8; 3],
    pub font_family: String,
    pub font_size: f32,
}

/// The host as panels see it.
#[derive(Clone, Debug, PartialEq)]
pub struct Host {
    /// The AE version BAE answers as (`26.2.1` by default).
    pub version: String,
    /// `en_US`, `zh_CN`.
    pub locale: String,
    pub skin: Skin,
}

fn ui_color([red, green, blue]: [u8; 3]) -> Value {
    json!({
        "type": 1,
        "antialiasLevel": 0,
        "color": {"red": red, "green": green, "blue": blue, "alpha": 255},
    })
}

/// `getHostEnvironment()`'s JSON.
pub fn environment(host: &Host) -> String {
    let skin = &host.skin;
    let [r, g, b] = skin.highlight;
    json!({
        "appName": crate::HOST,
        "appVersion": host.version,
        "appLocale": host.locale,
        "appUILocale": host.locale,
        "appId": crate::HOST,
        "isAppOnline": true,
        "appSkinInfo": {
            "baseFontFamily": skin.font_family,
            "baseFontSize": skin.font_size,
            "appBarBackgroundColor": ui_color(skin.app_bar_background),
            "panelBackgroundColor": ui_color(skin.panel_background),
            "appBarBackgroundColorSRGB": ui_color(skin.app_bar_background),
            "panelBackgroundColorSRGB": ui_color(skin.panel_background),
            "systemHighlightColor": {"red": r, "green": g, "blue": b, "alpha": 255},
        },
    })
    .to_string()
}

/// `getCurrentApiVersion()`'s JSON.
pub fn api_version() -> String {
    let (major, minor, micro) = CEP_VERSION;
    json!({"major": major.to_string(), "minor": minor.to_string(), "micro": micro.to_string()})
        .to_string()
}

/// `path` as the `file:` URI `getSystemPath` returns (CSInterface decodes
/// it and strips `file:///` on Windows, `file://` on macOS).
pub fn file_uri(path: &Path) -> String {
    let text = crate::files::plain(path).replace('\\', "/");
    let mut out = String::from(if text.starts_with("//") {
        "file:"
    } else if text.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    // encodeURI: keep what it keeps, escape the rest as UTF-8.
    for byte in text.bytes() {
        let keep = byte.is_ascii_alphanumeric() || b";,/?:@&=+$-_.!~*'()#".contains(&byte);
        if keep {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Where `getSystemPath(type)` points.
#[derive(Clone, Debug)]
pub struct SystemPaths<'a> {
    pub user_data: &'a Path,
    pub common_files: &'a Path,
    pub my_documents: &'a Path,
    /// The BAE executable (AE's `hostApplication`).
    pub host_application: &'a Path,
}

/// `getSystemPath()` for every type CSInterface knows, for the extension
/// in `extension_folder`.
pub fn system_paths(paths: &SystemPaths<'_>, extension_folder: &Path) -> Value {
    json!({
        "userData": file_uri(paths.user_data),
        "commonFiles": file_uri(paths.common_files),
        "myDocuments": file_uri(paths.my_documents),
        // CEP 12 maps the deprecated application alias to the bundle.
        "application": file_uri(extension_folder),
        "extension": file_uri(extension_folder),
        "hostApplication": file_uri(paths.host_application),
    })
}

fn kind_name(kind: UiKind) -> &'static str {
    match kind {
        UiKind::Panel => "Panel",
        UiKind::Modeless => "Modeless",
        UiKind::ModalDialog => "ModalDialog",
        UiKind::Invisible => "Invisible",
        UiKind::Custom => "Custom",
    }
}

fn runtime_bound(bound: &crate::version::Bound) -> Value {
    let mut parts = bound.version.splitn(4, '.');
    let mut number = || {
        parts
            .next()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0)
    };
    let (major, minor, micro) = (number(), number(), number());
    let mut version = json!({"major": major, "minor": minor, "micro": micro});
    if let Some(special) = parts.next().filter(|s| !s.is_empty()) {
        version["special"] = special.into();
    }
    json!({"version": version, "inclusive": bound.inclusive})
}

/// One entry of getExtensions. CEP 12 stops serializing at the first
/// missing geometry pair, even if a later one is present.
pub fn extension_info(bundle: &Bundle, extension: &Extension) -> Value {
    let mut info = json!({
        "id": extension.id,
        "name": extension.menu.as_ref().unwrap_or(&extension.id),
        "mainPath": extension.main_path.as_deref().map(crate::files::plain),
        "basePath": crate::files::plain(&bundle.folder),
        "windowType": kind_name(extension.kind),
    });
    for (width, height, size) in [
        ("width", "height", extension.size),
        ("minWidth", "minHeight", extension.min_size),
        ("maxWidth", "maxHeight", extension.max_size),
    ] {
        let Some([w, h]) = size else { return info };
        info[width] = w.into();
        info[height] = h.into();
    }
    info["defaultExtensionDataXML"] = extension.default_data_xml.as_str().into();
    info["specialExtensionDataXML"] = extension.special_data_xml.as_str().into();
    info["requiredRuntimeList"] = bundle
        .required_runtimes
        .iter()
        .map(|(name, range)| {
            let mut runtime = json!({"name": name, "versionRange": {}});
            if let Some(min) = &range.min {
                runtime["versionRange"]["lowerBound"] = runtime_bound(min);
            }
            if let Some(max) = &range.max {
                runtime["versionRange"]["upperBound"] = runtime_bound(max);
            }
            runtime
        })
        .collect();
    info["isAutoVisible"] = extension.auto_visible.into();
    info["isPluginExtension"] = false.into();
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_and_paths_in_cep_shapes() {
        let host = Host {
            version: app_version("26.2"),
            locale: "zh_CN".into(),
            skin: Skin {
                panel_background: [35, 35, 35],
                app_bar_background: [30, 30, 30],
                highlight: [46, 136, 220],
                font_family: "Segoe UI".into(),
                font_size: 10.0,
            },
        };
        let env: Value = serde_json::from_str(&environment(&host)).unwrap();
        assert_eq!(env["appName"], "AEFT");
        assert_eq!(env["appVersion"], "26.2.1");
        assert_eq!(
            env["appSkinInfo"]["panelBackgroundColor"]["color"]["red"],
            35
        );
        assert_eq!(env["appSkinInfo"]["systemHighlightColor"]["blue"], 220);
        assert_eq!(
            file_uri(Path::new("/Users/me/Library/Application Support/扩展")),
            "file:///Users/me/Library/Application%20Support/%E6%89%A9%E5%B1%95"
        );
        assert_eq!(
            file_uri(Path::new(r"C:\Program Files\Adobe")),
            "file:///C:/Program%20Files/Adobe"
        );
        let folder = Path::new(r"\\?\c:\示例 1");
        let paths = system_paths(
            &SystemPaths {
                user_data: folder,
                common_files: folder,
                my_documents: folder,
                host_application: Path::new(r"\\?\C:\App 1\bae.exe"),
            },
            folder,
        );
        assert_eq!(paths["application"], paths["extension"]);
        assert_eq!(paths["extension"], "file:///c:/%E7%A4%BA%E4%BE%8B%201");
        assert_eq!(paths["hostApplication"], "file:///C:/App%201/bae.exe");
        assert_eq!(
            file_uri(Path::new(r"\\?\UNC\nas\share\a")),
            "file://nas/share/a"
        );
        let api: Value = serde_json::from_str(&api_version()).unwrap();
        assert_eq!(api, json!({"major":"12", "minor":"0", "micro":"1"}));
    }

    #[test]
    fn selected_ae_release_and_measured_default() {
        for selected in ["", "26", "26.2", "26.2.1", "x", "20..5", "1.2.3.4"] {
            assert_eq!(app_version(selected), "26.2.1");
        }
        assert_eq!(app_version("25"), "25.0.0");
        assert_eq!(app_version("25.4"), "25.4.0");
        assert_eq!(app_version("26.2.0"), "26.2.0");
        assert_eq!(app_version("25.4.3"), "25.4.3");
    }

    #[test]
    fn extension_info_matches_cep_geometry_and_dispatch() {
        let xml = r#"<ExtensionManifest>
          <ExtensionList><Extension Id="one"/><Extension Id="two"/><Extension Id="three"/></ExtensionList>
          <ExecutionEnvironment><RequiredRuntimeList>
            <RequiredRuntime Name="CSXS" Version="9.0"/>
            <RequiredRuntime Name="Other" Version="[9.2,15.1)"/>
          </RequiredRuntimeList></ExecutionEnvironment>
          <DispatchInfoList>
            <Extension Id="one">
              <DispatchInfo><ExtensionData><Title>A &amp; B</Title></ExtensionData></DispatchInfo>
              <DispatchInfo Host="AEFT"><ExtensionData><Flag/></ExtensionData></DispatchInfo>
              <DispatchInfo Host="PPRO"><ExtensionData>elsewhere</ExtensionData></DispatchInfo>
            </Extension>
            <Extension Id="two"><DispatchInfo><ExtensionData><Title>Common</Title></ExtensionData></DispatchInfo></Extension>
            <Extension Id="three"><DispatchInfo Host="AEFT"><ExtensionData><![CDATA[<a/>]]></ExtensionData></DispatchInfo></Extension>
          </DispatchInfoList>
        </ExtensionManifest>"#;
        let bundle =
            crate::manifest::parse(Path::new("/x"), xml, &Default::default(), "AEFT").unwrap();
        let describe = |i: usize, min, max| {
            let mut item = bundle.extensions[i].clone();
            item.size = Some([202, 203]);
            item.min_size = min;
            item.max_size = max;
            extension_info(&bundle, &item)
        };
        let min = Some([102, 103]);
        let max = Some([402, 403]);
        assert_eq!(describe(0, None, max).as_object().unwrap().len(), 7);
        let short = describe(0, min, None);
        assert_eq!(short.as_object().unwrap().len(), 9);
        assert_eq!(short["minWidth"], 102);
        assert!(short.get("requiredRuntimeList").is_none());
        let info = describe(0, min, max);
        assert_eq!(info["defaultExtensionDataXML"], "");
        assert_eq!(
            info["specialExtensionDataXML"],
            "<ExtensionData><Title>A &amp; B</Title></ExtensionData>"
        );
        let list = &info["requiredRuntimeList"];
        assert_eq!(
            list[0],
            json!({"name":"CSXS", "versionRange":{
                "lowerBound":{"version":{"major":9,"minor":0,"micro":0},"inclusive":true}
            }})
        );
        let other = &list[1]["versionRange"];
        assert_eq!(other["lowerBound"]["version"]["minor"], 2);
        assert_eq!(other["lowerBound"]["inclusive"], true);
        assert_eq!(other["upperBound"]["version"]["major"], 15);
        assert_eq!(other["upperBound"]["inclusive"], false);
        let shared = describe(1, min, max);
        assert_eq!(
            shared["defaultExtensionDataXML"],
            "<ExtensionData><Title>Common</Title></ExtensionData>"
        );
        assert_eq!(shared["specialExtensionDataXML"], "");
        let specific = describe(2, min, max);
        assert_eq!(specific["defaultExtensionDataXML"], "");
        assert_eq!(
            specific["specialExtensionDataXML"],
            "<ExtensionData><![CDATA[<a/>]]></ExtensionData>"
        );
    }
}
