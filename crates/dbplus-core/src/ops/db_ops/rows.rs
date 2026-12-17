use super::*;

pub fn mssql_datetime2(value: tiberius::time::DateTime2) -> Option<chrono::NaiveDateTime> {
    Some(
        cell_format::mssql_date(value.date().days())?.and_time(cell_format::mssql_time(
            value.time().increments(),
            value.time().scale(),
        )?),
    )
}

pub fn mssql_cell_to_string(value: &tiberius::ColumnData<'_>) -> String {
    use tiberius::ColumnData;

    match value {
        ColumnData::U8(value) => value.map(|value| value.to_string()),
        ColumnData::I16(value) => value.map(|value| value.to_string()),
        ColumnData::I32(value) => value.map(|value| value.to_string()),
        ColumnData::I64(value) => value.map(|value| value.to_string()),
        ColumnData::F32(value) => value.map(|value| value.to_string()),
        ColumnData::F64(value) => value.map(|value| value.to_string()),
        ColumnData::Bit(value) => value.map(|value| value.to_string()),
        ColumnData::String(value) => value.as_ref().map(|value| value.to_string()),
        ColumnData::Guid(value) => value.map(|value| value.to_string()),
        ColumnData::Binary(value) => value.as_ref().map(|bytes| {
            format!(
                "0x{}",
                bytes
                    .iter()
                    .map(|byte| format!("{byte:02X}"))
                    .collect::<String>()
            )
        }),
        ColumnData::Numeric(value) => value.map(|value| value.to_string()),
        ColumnData::Xml(value) => value.as_ref().map(|value| value.to_string()),
        ColumnData::DateTime(value) => value.map(|value| {
            cell_format::mssql_datetime(value.days(), value.seconds_fragments())
                .map_or_else(|| format!("{value:?}"), |v| v.to_string())
        }),
        ColumnData::SmallDateTime(value) => value.map(|value| {
            cell_format::mssql_smalldatetime(value.days(), value.seconds_fragments())
                .map_or_else(|| format!("{value:?}"), |v| v.to_string())
        }),
        ColumnData::Time(value) => value.map(|value| {
            cell_format::mssql_time(value.increments(), value.scale())
                .map_or_else(|| format!("{value:?}"), |v| v.to_string())
        }),
        ColumnData::Date(value) => value.map(|value| {
            cell_format::mssql_date(value.days())
                .map_or_else(|| format!("{value:?}"), |v| v.to_string())
        }),
        ColumnData::DateTime2(value) => value.map(|value| {
            mssql_datetime2(value).map_or_else(|| format!("{value:?}"), |v| v.to_string())
        }),
        ColumnData::DateTimeOffset(value) => value.map(|value| {
            mssql_datetime2(value.datetime2()).map_or_else(
                || format!("{value:?}"),
                |utc| cell_format::mssql_datetimeoffset(utc, value.offset()),
            )
        }),
    }
    .unwrap_or_else(|| "NULL".to_string())
}

pub fn mssql_rows_to_result(rows: Vec<tiberius::Row>) -> QueryResult {
    let columns = rows
        .first()
        .map(|row| {
            row.columns()
                .iter()
                .map(|column| column.name().to_string())
                .collect()
        })
        .unwrap_or_default();
    let rows = rows
        .iter()
        .map(|row| {
            row.cells()
                .map(|(_, value)| mssql_cell_to_string(value))
                .collect()
        })
        .collect();
    QueryResult { columns, rows }
}

pub fn oracle_select_result(
    connection: &oracle::Connection,
    statement: &str,
) -> CoreResult<QueryResult> {
    let result_set = connection
        .query(statement, &[])
        .map_err(|e| CoreError::from(e).with_message("Oracle query failed"))?;
    let columns = result_set
        .column_info()
        .iter()
        .map(|column| column.name().to_string())
        .collect();
    let mut result_rows = Vec::new();
    for row in result_set {
        let row = row.map_err(|_| CoreError::other("Failed to read an Oracle query row"))?;
        result_rows.push(row.sql_values().iter().map(ToString::to_string).collect());
    }
    Ok(QueryResult {
        columns,
        rows: result_rows,
    })
}
