use std::sync::Arc;

/// Wakes the UI thread after background work changed something it draws.
pub type Wake = Arc<dyn Fn() + Send + Sync>;
