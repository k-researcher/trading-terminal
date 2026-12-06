//! UI-independent state and deterministic demo for the research workspace.

pub mod backtest;
pub mod chart_model;
pub mod history;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Research,
    Backtest,
}

#[derive(Debug, Default)]
pub struct Workspace {
    active: Panel,
}

impl Workspace {
    pub fn active(&self) -> Panel {
        self.active
    }

    /// Return whether observers need to redraw.
    pub fn select(&mut self, panel: Panel) -> bool {
        if self.active == panel {
            return false;
        }
        self.active = panel;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_in_research_lab() {
        assert_eq!(Workspace::default().active(), Panel::Research);
    }

    #[test]
    fn redraws_only_on_changes() {
        let mut workspace = Workspace::default();
        assert!(workspace.select(Panel::Backtest));
        assert_eq!(workspace.active(), Panel::Backtest);
        assert!(!workspace.select(Panel::Backtest));
        assert!(workspace.select(Panel::Research));
    }
}
