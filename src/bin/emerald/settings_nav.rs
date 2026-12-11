//! The Settings window's pages and how they are grouped in the sidebar.
use crate::plugins::Plugin;

/// One page of the Settings window.
#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
pub enum Section {
    #[default]
    Sync,
    Devices,
    Hosted,
    Vaults,
    System,
    Updates,
    Experimental,
    Appearance,
    Editor,
    Shortcuts,
    Plugins,
    DailyNotes,
    Templates,
    UniqueNote,
    FileRecovery,
    About,
}

/// The sidebar's groups, top to bottom, each with its pages in order.
pub const GROUPS: [(&str, &[Section]); 5] = [
    ("SYNC", &[Section::Sync, Section::Devices, Section::Hosted]),
    ("GENERAL", &[Section::Vaults, Section::System, Section::Updates, Section::Experimental]),
    ("PREFERENCES", &[Section::Appearance, Section::Editor, Section::Shortcuts]),
    (
        "PLUGINS",
        &[Section::Plugins, Section::DailyNotes, Section::Templates, Section::UniqueNote, Section::FileRecovery],
    ),
    ("ABOUT", &[Section::About]),
];

impl Section {
    /// The name in the sidebar.
    pub fn label(self) -> &'static str {
        match self {
            Self::Sync => "Sync",
            Self::Devices => "Devices",
            Self::Hosted => "Hosted Sync",
            Self::Vaults => "Vaults",
            Self::System => "System",
            Self::Updates => "Updates",
            Self::Experimental => "Experimental",
            Self::Appearance => "Appearance",
            Self::Editor => "Editor",
            Self::Shortcuts => "Shortcuts",
            Self::Plugins => "Core plugins",
            Self::DailyNotes => "Daily notes",
            Self::Templates => "Templates",
            Self::UniqueNote => "Unique note",
            Self::FileRecovery => "File recovery",
            Self::About => "About",
        }
    }

    /// The icon's name in the sidebar.
    pub fn icon(self) -> &'static str {
        match self {
            Self::Sync => "sync",
            Self::Devices => "devices",
            Self::Hosted => "cloud",
            Self::Vaults => "vault",
            Self::System => "system",
            Self::Updates => "update",
            Self::Experimental => "lab",
            Self::Appearance => "theme",
            Self::Editor => "edit",
            Self::Shortcuts => "keys",
            Self::Plugins => "plug",
            Self::DailyNotes => "today",
            Self::Templates => "template",
            Self::UniqueNote => "note",
            Self::FileRecovery => "history",
            Self::About => "info",
        }
    }

    /// The heading and the one-line description above the page.
    pub fn title_desc(self) -> (&'static str, &'static str) {
        match self {
            Self::Sync => ("Sync", "This vault's connection to an Emerald server."),
            Self::Devices => ("Devices", "Connect a phone or another computer, or let this computer be the server."),
            Self::Hosted => ("Hosted Sync", "Support Emerald and skip the server setup."),
            Self::Vaults => ("Vaults", "The folders of notes Emerald knows about."),
            Self::System => ("System", "How Emerald runs on this computer."),
            Self::Updates => ("Updates", "Which versions Emerald offers you, and when it looks for them."),
            Self::Experimental => ("Experimental", "New features to try before they are finished."),
            Self::Appearance => ("Appearance", "How Emerald looks."),
            Self::Editor => ("Editor", "How writing and reading notes behaves."),
            Self::Shortcuts => ("Keyboard shortcuts", "Faster ways to do common things."),
            Self::Plugins => ("Core plugins", "Turn features on or off. A plugin that is off uses no memory or processor time."),
            Self::DailyNotes => ("Daily notes", "Options of the Daily notes plugin."),
            Self::Templates => ("Templates", "Options of the Templates plugin."),
            Self::UniqueNote => ("Unique note creator", "Options of the Unique note plugin."),
            Self::FileRecovery => ("File recovery", "Options of the File recovery plugin."),
            Self::About => ("About", "Version and where to learn more."),
        }
    }

    /// The plugin a page belongs to; the page is only there while that plugin is on.
    pub fn plugin(self) -> Option<Plugin> {
        match self {
            Self::DailyNotes => Some(Plugin::DailyNotes),
            Self::Templates => Some(Plugin::Templates),
            Self::UniqueNote => Some(Plugin::UniqueNote),
            Self::FileRecovery => Some(Plugin::FileRecovery),
            _ => None,
        }
    }

    /// The page a command-palette entry opens, by its id.
    pub fn from_id(id: &str) -> Option<Section> {
        Some(match id {
            "settings" => Self::Sync,
            "devices" => Self::Devices,
            "vaults" => Self::Vaults,
            "system" => Self::System,
            "updates" => Self::Updates,
            "experimental" => Self::Experimental,
            "appearance" => Self::Appearance,
            "editor" => Self::Editor,
            "shortcuts" => Self::Shortcuts,
            "plugins" => Self::Plugins,
            _ => return None,
        })
    }
}

/// The options page of a plugin, if it has one.
pub fn page(p: Plugin) -> Option<Section> {
    match p {
        Plugin::DailyNotes => Some(Section::DailyNotes),
        Plugin::Templates => Some(Section::Templates),
        Plugin::UniqueNote => Some(Section::UniqueNote),
        Plugin::FileRecovery => Some(Section::FileRecovery),
        _ => None,
    }
}

/// Whether a page is listed: a plugin's page only while that plugin is on.
pub fn visible(s: Section, on: impl Fn(Plugin) -> bool) -> bool {
    s.plugin().map_or(true, on)
}

/// The page to show for `s`: the plugin list when its own page is gone because the plugin is off.
pub fn shown(s: Section, on: impl Fn(Plugin) -> bool) -> Section {
    if visible(s, on) {
        s
    } else {
        Section::Plugins
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [Section; 16] = [
        Section::Sync, Section::Devices, Section::Hosted, Section::Vaults, Section::System, Section::Updates, Section::Experimental,
        Section::Appearance, Section::Editor, Section::Shortcuts, Section::Plugins, Section::DailyNotes,
        Section::Templates, Section::UniqueNote, Section::FileRecovery, Section::About,
    ];

    #[test]
    fn every_section_once() {
        let flat: Vec<Section> = GROUPS.iter().flat_map(|g| g.1.iter().copied()).collect();
        assert_eq!(flat.len(), 16);
        for s in ALL {
            assert_eq!(flat.iter().filter(|x| **x == s).count(), 1, "{s:?}");
        }
    }

    #[test]
    fn group_names() {
        assert_eq!(GROUPS.map(|g| g.0), ["SYNC", "GENERAL", "PREFERENCES", "PLUGINS", "ABOUT"]);
    }

    #[test]
    fn plugin_pages() {
        for s in ALL {
            let want = match s {
                Section::DailyNotes => Some(Plugin::DailyNotes),
                Section::Templates => Some(Plugin::Templates),
                Section::UniqueNote => Some(Plugin::UniqueNote),
                Section::FileRecovery => Some(Plugin::FileRecovery),
                _ => None,
            };
            assert_eq!(s.plugin(), want, "{s:?}");
        }
        for p in Plugin::ALL {
            assert_eq!(p.has_options(), ALL.iter().any(|s| s.plugin() == Some(p)), "{p:?}");
        }
    }

    #[test]
    fn plugin_to_page() {
        assert_eq!(page(Plugin::DailyNotes), Some(Section::DailyNotes));
        assert_eq!(page(Plugin::Templates), Some(Section::Templates));
        assert_eq!(page(Plugin::UniqueNote), Some(Section::UniqueNote));
        assert_eq!(page(Plugin::FileRecovery), Some(Section::FileRecovery));
        assert_eq!(page(Plugin::Graph), None);
        for p in Plugin::ALL {
            if p.has_options() {
                assert_eq!(page(p).and_then(Section::plugin), Some(p), "{p:?}");
            } else {
                assert_eq!(page(p), None, "{p:?}");
            }
        }
    }

    #[test]
    fn page_falls_back_when_plugin_off() {
        assert_eq!(shown(Section::Templates, |_| false), Section::Plugins);
        assert_eq!(shown(Section::Templates, |_| true), Section::Templates);
        assert_eq!(shown(Section::Sync, |_| false), Section::Sync);
        assert!(!visible(Section::DailyNotes, |_| false));
        assert!(visible(Section::About, |_| false));
    }

    #[test]
    fn old_ids_map_to_pages() {
        assert_eq!(Section::from_id("settings"), Some(Section::Sync));
        assert_eq!(Section::from_id("plugins"), Some(Section::Plugins));
        assert_eq!(Section::from_id("vaults"), Some(Section::Vaults));
        assert_eq!(Section::from_id("system"), Some(Section::System));
        assert_eq!(Section::from_id("updates"), Some(Section::Updates));
        assert_eq!(Section::from_id("shortcuts"), Some(Section::Shortcuts));
        assert_eq!(Section::from_id("appearance"), Some(Section::Appearance));
        assert_eq!(Section::from_id("devices"), Some(Section::Devices));
        assert_eq!(Section::from_id("editor"), Some(Section::Editor));
        assert_eq!(Section::from_id("nonsense"), None);
    }

    #[test]
    fn labels() {
        let want = [
            "Sync", "Devices", "Hosted Sync", "Vaults", "System", "Updates", "Experimental", "Appearance", "Editor", "Shortcuts",
            "Core plugins", "Daily notes", "Templates", "Unique note", "File recovery", "About",
        ];
        for (s, w) in ALL.iter().zip(want) {
            assert_eq!(s.label(), w);
        }
    }
}
