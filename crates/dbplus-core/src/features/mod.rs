//! Pure product logic shared with the UI: completion, engines, filters, URLs, the updater manifest.
//! No UI toolkit, no I/O: everything here is unit tested.

pub mod completion;
pub mod completion_data;
pub mod connection_url;
pub mod data_export;
pub mod defaults;
pub mod engines;
pub mod filter_model;
pub mod relationship_colors;
pub mod relative_time;
pub mod row_identifier;
pub mod sensitive;
pub mod table_creator;
pub mod updater;
