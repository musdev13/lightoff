
use anyhow::{anyhow, Context, Result};
use lightoff::{Lightoff, models::SearchResponse};
use serde_json::{json, Value};
use std::{
    env,
    fs,
    path::PathBuf,
    process::Command,
};

const DEFAULT_PROFILE: &str = "floorp-profile";

fn data_path() -> Result<PathBuf> {
    let home = env::var("HOME").context("Не удалось определить HOME")?;

    Ok(PathBuf::from(home)
        .join(".local/share/lightoff/latest.json"))
}

fn print_json(value: &Value) {
    println!("{}", serde_json::to_string_pretty(value).unwrap());
}

fn load_schedule() -> Result<Value> {
    let path = data_path()?;

    let content = fs::read_to_string(&path)
        .with_context(|| format!(
            "График не найден: {}\nСначала выполни `lightoff fetch`.",
            path.display()
        ))?;

    Ok(serde_json::from_str(&content)?)
}

fn save_schedule(schedule: &SearchResponse) -> Result<PathBuf> {
    let path = data_path()?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let content = serde_json::to_string_pretty(schedule)?;
    fs::write(&path, content)?;

    Ok(path)
}

fn get_rows(schedule: &Value) -> Vec<&Value> {
    let mut rows = Vec::new();

    if let Some(tables) = schedule["tables"].as_array() {
        for table in tables {
            if let Some(table_rows) = table["rows"].as_array() {
                rows.extend(table_rows.iter());
            }
        }
    }

    rows
}

fn get_segments(cell: &Value) -> Vec<&Value> {
    cell["segments"]
        .as_array()
        .map(|segments| segments.iter().collect())
        .unwrap_or_default()
}

fn get_level(cell: &Value) -> String {
    get_segments(cell)
        .first()
        .map(|segment| {
            let level = &segment["level"];

            if let Some(value) = level.as_str() {
                value.to_string()
            } else if let Some(value) = level.as_i64() {
                value.to_string()
            } else if let Some(value) = segment["type"].as_str() {
                value.to_string()
            } else {
                "unknown".to_string()
            }
        })
        .unwrap_or_else(|| "unknown".to_string())
}

fn get_label(cell: &Value) -> String {
    get_segments(cell)
        .first()
        .and_then(|segment| segment["label"].as_str())
        .unwrap_or("Відключення")
        .to_string()
}

fn date_epoch(date: &str, hour: u32) -> Option<i64> {
    let date = date.trim();

    let normalized = if date.contains('.') {
        let parts: Vec<&str> = date.split('.').collect();

        if parts.len() != 3 {
            return None;
        }

        format!("{}-{}-{}", parts[2], parts[1], parts[0])
    } else {
        date.to_string()
    };

    let date_time = format!("{normalized} {hour:02}:00:00");

    let output = Command::new("date")
        .args(["-d", &date_time, "+%s"])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .ok()
}

fn current_timestamp() -> Result<i64> {
    let output = Command::new("date")
        .arg("+%s")
        .output()
        .context("Не удалось получить текущее время")?;

    Ok(String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()?)
}

fn parse_hour_range(hour: &str) -> Option<(u32, u32)> {
    let digits: String = hour
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();

    if digits.len() != 4 {
        return None;
    }

    let start: u32 = digits[0..2].parse().ok()?;
    let end: u32 = digits[2..4].parse().ok()?;

    Some((start, end))
}

fn collect_outages(schedule: &Value) -> Vec<Value> {
    let mut outages = Vec::new();

    for row in get_rows(schedule) {
        let date = row["date"]
            .as_str()
            .or_else(|| row["label"].as_str())
            .unwrap_or("");

        let Some(cells) = row["cells"].as_array() else {
            continue;
        };

        for cell in cells {
            let segments = get_segments(cell);

            if segments.is_empty() {
                continue;
            }

            let hour = cell["hour"].as_str().unwrap_or("");

            let Some((start_hour, end_hour)) = parse_hour_range(hour) else {
                continue;
            };

            let Some(start) = date_epoch(date, start_hour) else {
                continue;
            };

            let mut end = date_epoch(date, end_hour).unwrap_or(start + 3600);

            if end_hour == 0 && start_hour == 23 {
                end = start + 3600;
            }

            outages.push(json!({
                "date": date,
                "hour": hour,
                "start": start,
                "end": end,
                "level": get_level(cell),
                "label": get_label(cell),
            }));
        }
    }

    outages.sort_by_key(|outage| {
        outage["start"].as_i64().unwrap_or(i64::MAX)
    });

    outages
}

fn print_full(schedule: &Value) {
    println!("ГРАФІК ВІДКЛЮЧЕНЬ");
    println!("=================");

    for row in get_rows(schedule) {
        let date = row["date"]
            .as_str()
            .or_else(|| row["label"].as_str())
            .unwrap_or("Невідома дата");

        println!("\n{date}");

        let Some(cells) = row["cells"].as_array() else {
            continue;
        };

        for cell in cells {
            let hour = cell["hour"].as_str().unwrap_or("??");

            if get_segments(cell).is_empty() {
                println!("  {hour}  Світло є");
            } else {
                println!(
                    "  {hour}  ВІДКЛЮЧЕННЯ | Рівень: {} | {}",
                    get_level(cell),
                    get_label(cell)
                );
            }
        }
    }
}


fn format_duration(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;

    format!("{hours:02}:{minutes:02}:{seconds:02}")
}

fn format_clock(timestamp: i64) -> String {
    let output = Command::new("date")
        .args(["-d", &format!("@{timestamp}"), "+%d.%m.%Y %H:%M"])
        .output();

    output
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| timestamp.to_string())
}

fn print_close(schedule: &Value, json_output: bool) -> Result<()> {
    let now = current_timestamp()?;
    let outages = collect_outages(schedule);

    // Объединяем смежные интервалы отключений.
    let mut merged: Vec<Value> = Vec::new();

    for outage in outages {
        let start = outage["start"].as_i64().unwrap_or(0);
        let end = outage["end"].as_i64().unwrap_or(0);

        if let Some(last) = merged.last_mut() {
            let last_end = last["end"].as_i64().unwrap_or(0);

            if start <= last_end {
                if end > last_end {
                    last["end"] = json!(end);
                }

                let level = outage["level"]
                    .as_str()
                    .unwrap_or("unknown")
                    .to_string();

                let levels = last["levels"]
                    .as_array_mut()
                    .unwrap();

                if !levels.iter().any(|v| v.as_str() == Some(&level)) {
                    levels.push(json!(level));
                }

                continue;
            }
        }

        merged.push(json!({
            "date": outage["date"],
            "start": start,
            "end": end,
            "levels": [outage["level"].as_str().unwrap_or("unknown")],
        }));
    }

    // Ищем текущее отключение. Если его нет — ближайшее будущее.
    let current = merged.iter().find(|outage| {
        let start = outage["start"].as_i64().unwrap_or(0);
        let end = outage["end"].as_i64().unwrap_or(0);
        start <= now && now < end
    });

    let (state, selected) = if let Some(outage) = current {
        ("current", Some(outage))
    } else {
        let upcoming = merged.iter().find(|outage| {
            outage["start"].as_i64().unwrap_or(0) > now
        });

        ("upcoming", upcoming)
    };

    let Some(outage) = selected else {
        if json_output {
            print_json(&json!({
                "state": "none",
                "message": "Нет текущих или предстоящих отключений"
            }));
        } else {
            println!("Текущих или предстоящих отключений нет.");
        }

        return Ok(());
    };

    let start = outage["start"].as_i64().unwrap_or(0);
    let end = outage["end"].as_i64().unwrap_or(0);

    let remaining = if state == "current" {
        end - now
    } else {
        start - now
    };

    let levels = outage["levels"].as_array()
        .cloned()
        .unwrap_or_default();

    let result = json!({
        "state": state,
        "start": start,
        "end": end,
        "start_time": format_clock(start),
        "end_time": format_clock(end),
        "levels": levels,
        "remaining_seconds": remaining,
        "remaining": format_duration(remaining),
    });

    if json_output {
        print_json(&result);
        return Ok(());
    }

    if state == "current" {
        println!("ТЕКУЩЕЕ ОТКЛЮЧЕНИЕ");
        println!("Свет отключён.");
        println!("До включения: {}", format_duration(remaining));
    } else {
        println!("БЛИЖАЙШЕЕ ОТКЛЮЧЕНИЕ");
        println!("До отключения: {}", format_duration(remaining));
    }

    println!(
        "Период: {} — {}",
        format_clock(start),
        format_clock(end)
    );

    println!(
        "Уровень: {}",
        levels.iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    );

    Ok(())
}

fn usage() {
    println!(
        "\
lightoff — VOE electricity schedule utility

Использование:
  lightoff fetch <city> <street> <house> [-j]
  lightoff full [-j]
  lightoff close <current|upcoming> [-j]

Команды:
  fetch       Получить и сохранить актуальный график
  full        Показать весь сохранённый график
  close       Информация о текущем или ближайших отключениях

Флаги:
  -j          Вывести результат в JSON
  -h, --help  Показать справку"
    );
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|arg| arg == flag)
}

async fn fetch(args: &[String], json_output: bool) -> Result<()> {
    let mut positional: Vec<&str> = Vec::new();
    let mut profile = DEFAULT_PROFILE.to_string();

    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];

        if arg == "-j" {
            i += 1;
            continue;
        }

        if arg == "--profile" {
            i += 1;

            if i >= args.len() {
                return Err(anyhow!("После --profile укажи путь к профилю"));
            }

            profile = args[i].clone();
            i += 1;
            continue;
        }

        if let Some(value) = arg.strip_prefix("--profile=") {
            if value.is_empty() {
                return Err(anyhow!("Укажи путь после --profile="));
            }

            profile = value.to_string();
            i += 1;
            continue;
        }

        positional.push(arg);
        i += 1;
    }

    if positional.len() != 3 {
        return Err(anyhow!(
            "Использование: lightoff fetch <city> <street> <house> [--profile PATH] [-j]"
        ));
    }

    let (city, street, house) = (
        positional[0],
        positional[1],
        positional[2],
    );

    println!("Подключение к Floorp...");
    let mut client = Lightoff::connect(&profile).await?;

    println!("Получение графика...");
    let result = client.search(city, street, house).await;

    client.close().await;

    let schedule = result?;

    if !schedule.ok {
        return Err(anyhow!("VOE вернул ошибку при получении графика"));
    }

    let path = save_schedule(&schedule)?;
    let value = serde_json::to_value(&schedule)?;

    if json_output {
        print_json(&value);
    } else {
        println!("График успешно получен.");
        println!("Сохранён: {}", path.display());
        print_full(&value);
    }

    Ok(())
}

async fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.is_empty() || has_flag(&args, "-h") || has_flag(&args, "--help") {
        usage();
        return Ok(());
    }

    let json_output = has_flag(&args, "-j");

    let command = args
        .first()
        .map(String::as_str)
        .unwrap_or("");

    match command {
        "fetch" => fetch(&args[1..], json_output).await,

        "full" => {
            let schedule = load_schedule()?;

            if json_output {
                print_json(&schedule);
            } else {
                print_full(&schedule);
            }

            Ok(())
        }

        "close" => {
            let schedule = load_schedule()?;
            print_close(&schedule, json_output)
        }

        _ => Err(anyhow!("Неизвестная команда: {command}")),
    }
}

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("Ошибка: {error:#}");
        std::process::exit(1);
    }
}
