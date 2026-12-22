//! How a mix sounds, from the plugin's settings. A missing or unknown value
//! takes the manifest's default, so a setup from before a field existed
//! still mixes the same way a new one does.

use kopuz_plugin_sdk::integration::Settings;

const DEFAULT_KEEP: u32 = 5_000;
const LIGHT_SWEEP_HZ: f32 = 300.;
const STRONG_SWEEP_HZ: f32 = 800.;
const DEFAULT_MID_DIP_DB: f32 = -6.;
/// Mid cuts the settings offer, so a typo cannot ask for -60 dB.
const MID_DIPS_DB: [f32; 4] = [0., -3., -6., -9.];
/// Mix lengths in bars.
pub const SHORT: usize = 4;
pub const MEDIUM: usize = 8;
pub const LONG: usize = 16;
/// For long intros and outros. Only as a person's choice: it takes twice the
/// audio to find this many bars.
pub const EXTRA_LONG: usize = 32;
/// The lengths auto picks from, shortest first.
pub const AUTO_LENGTHS: [usize; 3] = [SHORT, MEDIUM, LONG];
/// The lengths a person may fix.
const FIXED_LENGTHS: [usize; 4] = [SHORT, MEDIUM, LONG, EXTRA_LONG];
/// How far before A's last bars the mix may start, to meet its outro.
pub const LOOKBACK_BARS: usize = 16;

/// Who plans the mix. The host hands the phone default (no local
/// analysis) to a new setup on a phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// AudioMuse-AI where it knows both songs, else this device.
    Auto,
    AudioMuse,
    Local,
}

impl Source {
    pub fn asks_audiomuse(self) -> bool {
        self != Source::Local
    }

    pub fn plans_here(self) -> bool {
        self != Source::AudioMuse
    }
}

/// Whose mids make room: B's until the swap, or A's while B comes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidDip {
    Incoming,
    Outgoing,
}

/// Whether A's highs fade out in the second half, leaving B's hats alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighSwap {
    On,
    Off,
}

/// Whether the mix starts where A's outro starts and lasts as long as B's intro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phrases {
    Follow,
    Ignore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bars {
    /// Chosen from the two tracks' loudness.
    Auto,
    Fixed(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRule {
    Ignore,
    /// Only mix keys next to each other on the Camelot wheel.
    Match,
}

/// The AudioMuse-AI server to ask; an empty address asks none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Server {
    pub url: String,
    pub token: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub source: Source,
    pub server: Server,
    /// Analyses kept in the store, per track.
    pub keep: u32,
    /// Where A's high-pass ends, `None` for no sweep.
    pub sweep_hz: Option<f32>,
    /// The mid cut; 0 for none.
    pub mid_dip_db: f32,
    pub mid_dip: MidDip,
    pub high_swap: HighSwap,
    pub phrases: Phrases,
    pub bars: Bars,
    pub key_rule: KeyRule,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            source: Source::Auto,
            server: Server::default(),
            keep: DEFAULT_KEEP,
            sweep_hz: Some(LIGHT_SWEEP_HZ),
            mid_dip_db: DEFAULT_MID_DIP_DB,
            mid_dip: MidDip::Incoming,
            high_swap: HighSwap::On,
            phrases: Phrases::Follow,
            bars: Bars::Auto,
            key_rule: KeyRule::Ignore,
        }
    }
}

impl Style {
    pub fn from_settings(settings: &Settings) -> Style {
        let base = Style::default();
        let get = |key: &str| settings.get(key).map(str::trim);

        Style {
            source: match get("source") {
                Some("audiomuse") => Source::AudioMuse,
                Some("local") => Source::Local,
                _ => base.source,
            },
            server: Server {
                url: get("url").unwrap_or_default().to_string(),
                token: get("token").unwrap_or_default().to_string(),
            },
            keep: get("max-analyses")
                .and_then(|value| value.parse().ok())
                .filter(|keep| *keep > 0)
                .unwrap_or(base.keep),
            sweep_hz: match get("sweep") {
                Some("off") => None,
                Some("strong") => Some(STRONG_SWEEP_HZ),
                _ => base.sweep_hz,
            },
            mid_dip_db: get("mid-dip")
                .and_then(|value| value.parse::<f32>().ok())
                .filter(|db| MID_DIPS_DB.contains(db))
                .unwrap_or(base.mid_dip_db),
            mid_dip: match get("mid-dip-on") {
                Some("playing") => MidDip::Outgoing,
                _ => base.mid_dip,
            },
            high_swap: match get("high-swap") {
                Some("false") => HighSwap::Off,
                _ => base.high_swap,
            },
            phrases: match get("phrases") {
                Some("false") => Phrases::Ignore,
                _ => base.phrases,
            },
            bars: get("bars")
                .and_then(|value| value.parse().ok())
                .filter(|bars| FIXED_LENGTHS.contains(bars))
                .map_or(base.bars, Bars::Fixed),
            key_rule: match get("key") {
                Some("match") => KeyRule::Match,
                _ => base.key_rule,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use kopuz_plugin_sdk::integration::Setting;

    use super::*;

    fn settings(pairs: &[(&str, &str)]) -> Settings {
        Settings::new(
            pairs
                .iter()
                .map(|(key, value)| Setting {
                    key: (*key).into(),
                    value: (*value).into(),
                })
                .collect(),
        )
    }

    #[test]
    fn no_settings_are_the_defaults() {
        assert_eq!(Style::from_settings(&settings(&[])), Style::default());
    }

    #[test]
    fn every_setting_is_read() {
        let style = Style::from_settings(&settings(&[
            ("source", "audiomuse"),
            ("url", " http://muse:8000 "),
            ("token", "t0k"),
            ("max-analyses", "20"),
            ("sweep", "strong"),
            ("mid-dip", "-9"),
            ("mid-dip-on", "playing"),
            ("high-swap", "false"),
            ("phrases", "false"),
            ("bars", "16"),
            ("key", "match"),
        ]));
        assert_eq!(
            style,
            Style {
                source: Source::AudioMuse,
                server: Server {
                    url: "http://muse:8000".into(),
                    token: "t0k".into(),
                },
                keep: 20,
                sweep_hz: Some(STRONG_SWEEP_HZ),
                mid_dip_db: -9.,
                mid_dip: MidDip::Outgoing,
                high_swap: HighSwap::Off,
                phrases: Phrases::Ignore,
                bars: Bars::Fixed(16),
                key_rule: KeyRule::Match,
            }
        );
        assert_eq!(
            Style::from_settings(&settings(&[("sweep", "off")])).sweep_hz,
            None
        );
    }

    #[test]
    fn values_outside_the_choices_take_the_default() {
        let style = Style::from_settings(&settings(&[
            ("max-analyses", "0"),
            ("mid-dip", "-60"),
            ("bars", "7"),
            ("key", "maybe"),
        ]));
        assert_eq!(style, Style::default());
    }

    const MANIFEST: &str = include_str!("../kopuz-plugin.toml");

    /// A manifest field's default, as a string.
    fn default_of(manifest: &toml::Table, key: &str) -> Option<String> {
        field(manifest, key)["default"].as_str().map(String::from)
    }

    fn field<'a>(manifest: &'a toml::Table, key: &str) -> &'a toml::Table {
        manifest["integration"]["field"]
            .as_array()
            .expect("fields")
            .iter()
            .filter_map(toml::Value::as_table)
            .find(|field| field["key"].as_str() == Some(key))
            .expect("field in manifest")
    }

    fn options(manifest: &toml::Table, key: &str) -> Vec<String> {
        field(manifest, key)["options"]
            .as_array()
            .expect("options")
            .iter()
            .map(|option| option["value"].as_str().expect("value").to_string())
            .collect()
    }

    #[test]
    fn the_settings_audiomuse_ignores_say_so() {
        let manifest: toml::Table = MANIFEST.parse().expect("manifest parses");
        let says_so = |key: &str| {
            let help = field(&manifest, key)["help"].as_str().expect("help");
            help.contains("mixes planned on this device")
        };

        for key in [
            "bars",
            "phrases",
            "sweep",
            "mid-dip",
            "mid-dip-on",
            "high-swap",
        ] {
            assert!(says_so(key), "{key}");
        }
        assert!(!says_so("key"), "the key rule holds for every plan");
    }

    #[test]
    fn the_manifest_and_the_crate_share_a_version() {
        // A release takes its tag from the manifest.
        let manifest: toml::Table = MANIFEST.parse().expect("manifest parses");
        assert_eq!(
            manifest["version"].as_str(),
            Some(env!("CARGO_PKG_VERSION")),
            "raise both kopuz-plugin.toml and Cargo.toml"
        );
    }

    #[test]
    fn the_manifest_defaults_are_the_style_defaults() {
        let manifest: toml::Table = MANIFEST.parse().expect("manifest parses");
        let keys = [
            "source",
            "bars",
            "phrases",
            "sweep",
            "mid-dip",
            "mid-dip-on",
            "high-swap",
            "key",
            "max-analyses",
        ];
        let defaults: Vec<(String, String)> = keys
            .iter()
            .map(|key| {
                (
                    key.to_string(),
                    default_of(&manifest, key).expect("default"),
                )
            })
            .collect();
        let pairs: Vec<(&str, &str)> = defaults
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let base = Style::default();

        // Defaults that are not a value `from_settings` matches on
        // ("light", "next", "auto") must equal the code's default.
        assert_eq!(Style::from_settings(&settings(&pairs)), base);
        assert_eq!(default_of(&manifest, "sweep").as_deref(), Some("light"));
        assert_eq!(base.sweep_hz, Some(LIGHT_SWEEP_HZ));
        assert_eq!(
            default_of(&manifest, "max-analyses"),
            Some(DEFAULT_KEEP.to_string())
        );
        assert_eq!(
            default_of(&manifest, "mid-dip"),
            Some(DEFAULT_MID_DIP_DB.to_string())
        );

        // from_settings reads these defaults as unknown and falls back to the
        // code's, so pin each one to the value it stands for.
        let named = [
            ("source", "auto", base.source == Source::Auto),
            ("bars", "auto", base.bars == Bars::Auto),
            ("phrases", "true", base.phrases == Phrases::Follow),
            ("mid-dip-on", "next", base.mid_dip == MidDip::Incoming),
            ("high-swap", "true", base.high_swap == HighSwap::On),
            ("key", "ignore", base.key_rule == KeyRule::Ignore),
        ];
        for (key, value, matches) in named {
            assert_eq!(default_of(&manifest, key).as_deref(), Some(value), "{key}");
            assert!(matches, "{key}: the code's default is not {value}");
        }
    }

    #[test]
    fn the_manifest_choices_are_the_style_choices() {
        let manifest: toml::Table = MANIFEST.parse().expect("manifest parses");
        let dips: Vec<String> = MID_DIPS_DB.iter().map(f32::to_string).collect();
        let bars: Vec<String> = FIXED_LENGTHS.iter().map(usize::to_string).collect();

        assert_eq!(options(&manifest, "mid-dip"), dips);
        assert_eq!(options(&manifest, "bars")[0], "auto");
        assert_eq!(options(&manifest, "bars")[1..], bars);
    }

    #[test]
    fn every_manifest_choice_means_something_different() {
        let manifest: toml::Table = MANIFEST.parse().expect("manifest parses");

        // An option the code does not know falls back to the default, so it
        // would read the same as another option, e.g. a renamed "playing".
        for key in ["source", "sweep", "mid-dip-on", "key"] {
            let styles: Vec<Style> = options(&manifest, key)
                .iter()
                .map(|value| Style::from_settings(&settings(&[(key, value.as_str())])))
                .collect();
            for (at, style) in styles.iter().enumerate() {
                assert!(
                    !styles[at + 1..].contains(style),
                    "{key}: two options read alike"
                );
            }
        }
    }
}
