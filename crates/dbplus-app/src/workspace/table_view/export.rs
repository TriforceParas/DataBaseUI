//! Exporting the selected rows or the whole table as CSV, JSON or SQL.

use super::*;

impl TableView {
    pub fn is_exporting(&self) -> bool {
        self.exporting
    }

    /// Which loaded columns take unquoted numbers in SQL exports.
    fn numeric_columns(&self, columns: &[String]) -> Vec<bool> {
        columns
            .iter()
            .map(|c| {
                self.schema
                    .iter()
                    .find(|s| s.name == *c)
                    .is_some_and(|s| data_text::is_numeric_type(&s.type_name))
            })
            .collect()
    }

    fn export_text(
        &self,
        format: ExportFormat,
        columns: &[String],
        rows: &[Vec<String>],
        cx: &App,
    ) -> String {
        let all: Vec<usize> = (0..rows.len()).collect();
        match format {
            ExportFormat::Csv => data_text::generate(Format::Csv, columns, rows, &all),
            ExportFormat::Json => data_text::generate(Format::Json, columns, rows, &all),
            ExportFormat::Sql => {
                let engine = self.session.read(cx).connection().engine();
                data_text::sql_inserts(
                    &self.table,
                    engine,
                    columns,
                    &self.numeric_columns(columns),
                    rows,
                )
            }
        }
    }

    /// The checked rows as shown (pending edits applied), shown columns only.
    pub fn export_selected(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        let indices = self.grid.read(cx).checked_rows();
        if indices.is_empty() {
            return;
        }
        let (columns, rows) = self.grid.read(cx).visible_data(&indices);
        let text = self.export_text(format, &columns, &rows, cx);
        cx.emit(TableViewEvent::ExportReady {
            extension: format.extension(),
            text,
            rows: rows.len(),
        });
    }

    /// Every row that matches the current filter, in the current sort order, shown columns only.
    /// Fetched page by page within the connection's row budget per request.
    pub fn export_table(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        if self.exporting {
            return;
        }
        let Some(session_id) = self.session.read(cx).session_id().cloned() else {
            return;
        };
        self.exporting = true;
        cx.notify();
        let backend = cx.global::<Services>().backend.clone();
        let row_limit = self.session.read(cx).connection().query_row_limit.max(1) as i64;
        let size = row_limit.min(100_000) as i32;
        let (table, filters) = (self.table.clone(), self.filters.clone());
        let sort = self.sort.as_ref().map(|(column, asc)| SortState {
            column: column.clone(),
            direction: if *asc { "ASC" } else { "DESC" }.into(),
        });
        cx.spawn(async move |this, cx| {
            let mut columns: Vec<String> = Vec::new();
            let mut rows: Vec<Vec<String>> = Vec::new();
            let mut page = 1;
            let outcome: Result<(), String> = loop {
                let task = backend.call({
                    let (session_id, table, filters, sort) = (
                        session_id.clone(),
                        table.clone(),
                        filters.clone(),
                        sort.clone(),
                    );
                    move |s| async move {
                        dbplus_core::ops::db_ops::get_table_data(
                            &s, session_id, table, page, size, filters, sort,
                        )
                        .await
                    }
                });
                match task.await {
                    Ok(response) => {
                        if columns.is_empty() {
                            columns = response.data.columns;
                        }
                        let got = response.data.rows.len();
                        rows.extend(response.data.rows);
                        if got < size as usize || rows.len() as i64 >= response.total_count {
                            break Ok(());
                        }
                        page += 1;
                    }
                    Err(error) => break Err(error.into_message()),
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.exporting = false;
                match outcome {
                    Ok(()) => {
                        if columns.is_empty() {
                            columns = this.schema.iter().map(|c| c.name.clone()).collect();
                        }
                        let hidden = this.grid.read(cx).hidden_columns().to_vec();
                        let keep: Vec<usize> = (0..columns.len())
                            .filter(|i| !hidden.contains(&columns[*i]))
                            .collect();
                        let shown: Vec<String> = keep.iter().map(|&i| columns[i].clone()).collect();
                        let rows: Vec<Vec<String>> = rows
                            .iter()
                            .map(|row| {
                                keep.iter()
                                    .map(|&i| row.get(i).cloned().unwrap_or_default())
                                    .collect()
                            })
                            .collect();
                        let text = this.export_text(format, &shown, &rows, cx);
                        cx.emit(TableViewEvent::ExportReady {
                            extension: format.extension(),
                            text,
                            rows: rows.len(),
                        });
                    }
                    Err(error) => cx.emit(TableViewEvent::ExportFailed(error)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportFormat {
    Csv,
    Json,
    Sql,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Csv => "csv",
            ExportFormat::Json => "json",
            ExportFormat::Sql => "sql",
        }
    }

    pub(super) fn icon(self) -> AppIcon {
        match self {
            ExportFormat::Csv => AppIcon::RiFileTextLine,
            ExportFormat::Json => AppIcon::RiFileCodeLine,
            ExportFormat::Sql => AppIcon::RiDatabase2Line,
        }
    }
}
