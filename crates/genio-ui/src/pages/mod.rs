pub mod capture;
pub mod diagnostics;
pub mod history;
pub mod overview;
pub mod providers;
pub mod questions;
pub mod results;
pub mod settings;

pub use capture::render_capture;
pub use diagnostics::render_diagnostics;
pub use history::render_history;
pub use overview::render_overview;
pub use providers::render_providers;
pub use questions::render_questions;
pub use results::render_results;
pub use settings::render_settings;
