//! Semantic palette shared between the desktop widgets and chart painter.
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Theme {
    #[default]
    Graphite,
    Slate,
}

impl Theme {
    pub(super) const ALL: [Self; 2] = [Self::Graphite, Self::Slate];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Graphite => "Графит",
            Self::Slate => "Сланец",
        }
    }
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Graphite => "graphite",
            Self::Slate => "slate",
        }
    }
    pub(super) fn read(path: &Path) -> Self {
        let value = std::fs::read_to_string(path).ok();
        Self::ALL
            .into_iter()
            .find(|t| Some(t.key()) == value.as_deref().map(str::trim))
            .unwrap_or_default()
    }
    pub(super) fn save(self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temp, self.key())?;
        if let Err(e) = std::fs::rename(&temp, path) {
            let _ = std::fs::remove_file(temp);
            return Err(e);
        }
        Ok(())
    }

    pub(super) fn palette(self) -> Palette {
        match self {
            Self::Graphite => Palette {
                canvas: 0x151719,
                surface: 0x202427,
                border: 0x343b42,
                ink: 0xe1e5e9,
                muted: 0x9ea9b3,
                accent: 0x83b8bd,
                hover: 0x292f34,
                selected: 0x303b40,
                action: 0x34484c,
                grid: 0x22282c,
                crosshair: 0x9ea9b3,
                secondary_period: 0x191d20,
                positive: 0x83b8bd,
                negative: 0xb79bcb,
            },
            Self::Slate => Palette {
                canvas: 0x101822,
                surface: 0x182330,
                border: 0x2b3a4b,
                ink: 0xdce5f0,
                muted: 0x99abbf,
                accent: 0x60c6b6,
                hover: 0x202f40,
                selected: 0x263b4f,
                action: 0x264942,
                grid: 0x202d3b,
                crosshair: 0x99abbf,
                secondary_period: 0x14202c,
                positive: 0x60c6b6,
                negative: 0xd0a36d,
            },
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub canvas: u32,
    pub surface: u32,
    pub border: u32,
    pub ink: u32,
    pub muted: u32,
    pub accent: u32,
    pub hover: u32,
    pub selected: u32,
    pub action: u32,
    pub grid: u32,
    pub crosshair: u32,
    pub secondary_period: u32,
    pub positive: u32,
    pub negative: u32,
}

impl Palette {
    pub fn execution(self, buy: bool) -> u32 {
        if buy { 0xc9dcff } else { 0xf5dce5 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_or_unknown_preference_defaults_to_graphite_and_switch_round_trips() {
        let dir = std::env::temp_dir().join(format!(
            "trading-terminal-theme-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("theme");
        assert_eq!(Theme::read(&path), Theme::Graphite);
        std::fs::write(&path, "unknown\n").unwrap();
        assert_eq!(Theme::read(&path), Theme::Graphite);
        for theme in [Theme::Slate, Theme::Graphite] {
            theme.save(&path).unwrap();
            assert_eq!(Theme::read(&path), theme);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn palettes_have_distinct_candle_and_execution_colors() {
        let graphite = Theme::Graphite.palette();
        let slate = Theme::Slate.palette();
        assert_ne!(graphite.canvas, slate.canvas);
        assert_ne!(graphite.negative, slate.negative);
        for p in [graphite, slate] {
            assert_ne!(p.positive, p.negative);
            for execution in [p.execution(true), p.execution(false)] {
                assert!(![p.positive, p.negative].contains(&execution));
            }
        }
    }
}
