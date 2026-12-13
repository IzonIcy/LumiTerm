//! Window chrome state: which tab is active, whether the window is maximized,
//! and the alpha values the chrome palette is built from.
//!
//! The tab count is passed in on every read instead of being stored here, so
//! closing a tab can never leave a stale count behind.

#[derive(Clone, Copy, Debug, Default)]
pub struct ChromeState {
    active_tab: usize,
    maximized: bool,
}

impl ChromeState {
    pub fn new() -> Self {
        Self::default()
    }

    /// The active tab, clamped to the tabs that actually exist.
    pub fn active_tab(&self, tab_count: usize) -> usize {
        self.active_tab.min(tab_count.saturating_sub(1))
    }

    pub fn set_active_tab(&mut self, index: usize, tab_count: usize) {
        if tab_count > 0 {
            self.active_tab = index.min(tab_count - 1);
        }
    }

    pub fn next_tab(&mut self, tab_count: usize) {
        if tab_count > 0 {
            self.active_tab = (self.active_tab(tab_count) + 1) % tab_count;
        }
    }

    pub fn previous_tab(&mut self, tab_count: usize) {
        if tab_count > 0 {
            let active = self.active_tab(tab_count);
            self.active_tab = if active == 0 {
                tab_count - 1
            } else {
                active - 1
            };
        }
    }

    pub fn toggle_maximized(&mut self) -> bool {
        self.maximized = !self.maximized;
        self.maximized
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpacityProfile {
    pub desktop_alpha: u8,
    pub window_alpha: u8,
    pub window_border_alpha: u8,
    pub titlebar_alpha: u8,
    pub tabbar_alpha: u8,
    pub terminal_alpha: u8,
    pub terminal_border_alpha: u8,
    pub shadow_alpha: u8,
}

pub fn default_opacity_profile() -> OpacityProfile {
    OpacityProfile {
        desktop_alpha: 0,
        window_alpha: 128,
        window_border_alpha: 64,
        titlebar_alpha: 96,
        tabbar_alpha: 108,
        terminal_alpha: 76,
        terminal_border_alpha: 56,
        shadow_alpha: 42,
    }
}

#[cfg(test)]
mod tests {
    use super::{ChromeState, default_opacity_profile};

    #[test]
    fn initializes_active_tab_to_zero() {
        let chrome = ChromeState::new();
        assert_eq!(chrome.active_tab(4), 0);
        assert_eq!(chrome.active_tab(0), 0);
    }

    #[test]
    fn active_tab_clamps_to_last_tab_when_out_of_range() {
        let mut chrome = ChromeState::new();
        chrome.set_active_tab(99, 3);
        assert_eq!(chrome.active_tab(3), 2);
    }

    #[test]
    fn set_active_tab_is_noop_when_there_are_no_tabs() {
        let mut chrome = ChromeState::new();
        chrome.set_active_tab(2, 0);
        assert_eq!(chrome.active_tab(0), 0);
    }

    #[test]
    fn reducing_tab_count_clamps_active_tab() {
        let mut chrome = ChromeState::new();
        chrome.set_active_tab(4, 5);
        assert_eq!(chrome.active_tab(3), 2);
    }

    #[test]
    fn zero_tab_count_resets_active_tab() {
        let mut chrome = ChromeState::new();
        chrome.set_active_tab(1, 2);
        assert_eq!(chrome.active_tab(0), 0);
    }

    #[test]
    fn next_tab_wraps_around_to_first_tab() {
        let mut chrome = ChromeState::new();
        chrome.set_active_tab(2, 3);
        chrome.next_tab(3);
        assert_eq!(chrome.active_tab(3), 0);
    }

    #[test]
    fn previous_tab_wraps_around_to_last_tab() {
        let mut chrome = ChromeState::new();
        chrome.previous_tab(3);
        assert_eq!(chrome.active_tab(3), 2);
    }

    #[test]
    fn toggle_maximized_flips_window_state() {
        let mut chrome = ChromeState::new();
        assert!(chrome.toggle_maximized());
        assert!(!chrome.toggle_maximized());
        assert!(chrome.toggle_maximized());
    }

    #[test]
    fn default_opacity_profile_sets_each_alpha() {
        let profile = default_opacity_profile();
        assert_eq!(profile.desktop_alpha, 0);
        assert_eq!(profile.window_alpha, 128);
        assert_eq!(profile.window_border_alpha, 64);
        assert_eq!(profile.titlebar_alpha, 96);
        assert_eq!(profile.tabbar_alpha, 108);
        assert_eq!(profile.terminal_alpha, 76);
        assert_eq!(profile.terminal_border_alpha, 56);
        assert_eq!(profile.shadow_alpha, 42);
    }
}
