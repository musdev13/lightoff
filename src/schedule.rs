use crate::models::{ScheduleRow, SearchResponse};

fn flush_free_interval(
    start: &mut Option<String>,
    end: &mut Option<String>,
    output: &mut Vec<String>,
) {
    if let (Some(start), Some(end)) = (start.take(), end.take()) {
        output.push(format!("{start}–{end} — свет есть"));
    }
}

pub fn format_schedule_row(row: &ScheduleRow) -> Vec<String> {
    let mut output = Vec::new();
    let mut free_start = None;
    let mut free_end = None;

    for cell in &row.cells {
        let is_free = cell.cell_class.as_deref() == Some("no_disconnection")
            && cell.segments.is_empty();

        if is_free {
            let parts: Vec<&str> = cell.hour.split('-').collect();

            if parts.len() == 2 {
                if free_start.is_none() {
                    free_start = Some(parts[0].to_string());
                }

                free_end = Some(parts[1].to_string());
            }

            continue;
        }

        flush_free_interval(&mut free_start, &mut free_end, &mut output);

        if !cell.segments.is_empty() {
            for segment in &cell.segments {
                let label = segment.label.as_deref().unwrap_or(&cell.hour);

                let level = segment
                    .level
                    .map(|v| format!("уровень {v}"))
                    .unwrap_or_else(|| "уровень неизвестен".to_string());

                output.push(format!("{label} — ОТКЛЮЧЕНИЕ ({level})"));
            }
        } else {
            let class = cell
                .cell_class
                .as_deref()
                .unwrap_or("неизвестный статус");

            output.push(format!("{} — {class}", cell.hour));
        }
    }

    flush_free_interval(&mut free_start, &mut free_end, &mut output);

    output
}

pub fn print_schedule(result: &SearchResponse) {
    println!("\n========== РАСПИСАНИЕ ==========");

    if result.tables.is_empty() {
        println!("Сайт не вернул таблицы расписания.");
    }

    for table in &result.tables {
        if let Some(listnum) = &table.listnum {
            println!("\nОчередь: {listnum}");
        }

        for row in &table.rows {
            println!();

            if let Some(label) = &row.label {
                println!("{label}");
            }

            if let Some(date) = &row.date {
                println!("Дата: {date}");
            }

            for line in format_schedule_row(row) {
                println!("  {line}");
            }
        }

        if let Some(message) = &table.message {
            if let Some(title) = &message.title {
                println!("\n{title}");
            }

            if let Some(text) = &message.text {
                println!("{text}");
            }
        }
    }

    if let Some(notification) = &result.notification {
        println!("\nУведомление:");

        if let Some(title) = &notification.title {
            println!("{title}");
        }

        if let Some(text) = &notification.text {
            println!("{text}");
        }
    }

    println!("\n================================");
}
