/// One CSS/SCSS diagnostic (`RANG3xx`) from compile or encapsulate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CssIssue {
    /// Stable machine code (for example `RANG301`).
    pub code: &'static str,
    /// Human-readable detail.
    pub message: String,
}

impl CssIssue {
    /// Builds an error-severity issue.
    pub fn error(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Compiled CSS text plus any issues collected during the pass.
#[derive(Clone, Debug, Default)]
pub struct CssResult {
    /// Flat CSS output (empty when parse failed hard).
    pub css: String,
    /// Diagnostics; empty means success for [`Self::ok`].
    pub issues: Vec<CssIssue>,
}

impl CssResult {
    /// True when no issues were recorded.
    #[must_use]
    pub const fn ok(&self) -> bool {
        self.issues.is_empty()
    }
}
