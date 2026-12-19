use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::{
    browser::BrowserSession,
    models::{
        AutocompleteItem, AutocompleteResponse, SearchResponse,
    },
};

fn js_string(value: &str) -> Result<String> {
    Ok(serde_json::to_string(value)?)
}

async fn browser_json(
    browser: &mut BrowserSession,
    expression: &str,
) -> Result<Value> {
    browser.evaluate(expression).await
}

pub(crate) async fn autocomplete(
    browser: &mut BrowserSession,
    kind: &str,
    query: &str,
    reference: &str,
) -> Result<Vec<AutocompleteItem>> {
    let kind_js = js_string(kind)?;
    let query_js = js_string(query)?;
    let reference_js = js_string(reference)?;

    let expression = format!(
        r#"
        (async () => {{
            const url = new URL("/api/autocomplete.php", location.origin);

            url.searchParams.set("type", {kind_js});
            url.searchParams.set("q", {query_js});
            url.searchParams.set("ref", {reference_js});

            const response = await fetch(url, {{
                method: "GET",
                credentials: "include"
            }});

            return JSON.stringify({{
                status: response.status,
                body: await response.text()
            }});
        }})()
        "#
    );

    let response = browser_json(browser, &expression).await?;
    let status = response["status"].as_u64().unwrap_or(0);
    let body = response["body"].as_str().unwrap_or("");

    if !(200..300).contains(&status) {
        bail!("Autocomplete {kind}: HTTP {status}\n{body}");
    }

    let result: AutocompleteResponse = serde_json::from_str(body)
        .with_context(|| format!("Некорректный ответ autocomplete {kind}"))?;

    if !result.ok {
        bail!("Сайт отклонил autocomplete-запрос: {kind}");
    }

    Ok(result.items)
}

fn normalize(value: &str) -> String {
    value.trim().to_lowercase().replace('ё', "е")
}

fn select_item(
    items: Vec<AutocompleteItem>,
    query: &str,
    kind: &str,
) -> Result<AutocompleteItem> {
    let normalized = normalize(query);

    if items.is_empty() {
        bail!("Для {kind} ничего не найдено: {query}");
    }

    if let Some(item) = items
        .iter()
        .find(|item| normalize(&item.label) == normalized)
    {
        return Ok(item.clone());
    }

    if kind == "улица" {
        if let Some(item) = items.iter().find(|item| {
            normalize(&item.label) == format!("вулиця {normalized}")
        }) {
            return Ok(item.clone());
        }
    }

    let matches: Vec<_> = items
        .iter()
        .filter(|item| normalize(&item.label).contains(&normalized))
        .collect();

    if matches.len() == 1 {
        return Ok(matches[0].clone());
    }

    if items.len() == 1 {
        return Ok(items.into_iter().next().unwrap());
    }

    let candidates = if matches.is_empty() {
        items.iter().collect::<Vec<_>>()
    } else {
        matches
    };

    bail!(
        "Не удалось однозначно выбрать {kind}:\n{}",
        candidates
            .iter()
            .map(|item| format!("  {} — {}", item.id, item.label))
            .collect::<Vec<_>>()
            .join("\n")
    )
}

pub(crate) async fn search_address(
    browser: &mut BrowserSession,
    csrf: &str,
    city: &AutocompleteItem,
    street: &AutocompleteItem,
    house: &AutocompleteItem,
) -> Result<SearchResponse> {
    let values = [
        js_string(csrf)?,
        js_string(&city.id)?,
        js_string(&city.label)?,
        js_string(&street.id)?,
        js_string(&street.label)?,
        js_string(&house.id)?,
        js_string(&house.label)?,
    ];

    let [csrf, city_id, city_label, street_id, street_label, house_id, house_label] =
        values.as_slice()
    else {
        unreachable!()
    };

    let expression = format!(
        r#"
        (async () => {{
            const form = new FormData();

            form.append("csrf", {csrf});
            form.append("selected_eic", "");
            form.append("website", "");
            form.append("type", "address");
            form.append("value", {house_id});

            form.append("city_id", {city_id});
            form.append("city_label", {city_label});
            form.append("street_id", {street_id});
            form.append("street_label", {street_label});
            form.append("house_id", {house_id});
            form.append("house_label", {house_label});

            const response = await fetch("/api/search.php", {{
                method: "POST",
                credentials: "include",
                headers: {{
                    "X-Requested-With": "XMLHttpRequest"
                }},
                body: form
            }});

            return JSON.stringify({{
                status: response.status,
                body: await response.text()
            }});
        }})()
        "#
    );

    let response = browser_json(browser, &expression).await?;
    let status = response["status"].as_u64().unwrap_or(0);
    let body = response["body"].as_str().unwrap_or("");

    if !(200..300).contains(&status) {
        bail!("Поиск завершился с HTTP {status}:\n{body}");
    }

    let result: SearchResponse =
        serde_json::from_str(body).context("Сервер вернул некорректный JSON")?;

    if !result.ok {
        bail!(
            "Сайт отклонил поиск:\n{}",
            serde_json::to_string_pretty(
                &serde_json::from_str::<Value>(body)?
            )?
        );
    }

    Ok(result)
}

pub(crate) async fn search(
    browser: &mut BrowserSession,
    csrf: &str,
    city_query: &str,
    street_query: &str,
    house_query: &str,
) -> Result<SearchResponse> {
    let cities = autocomplete(browser, "city", city_query, "").await?;
    let city = select_item(cities, city_query, "город")?;

    let streets = autocomplete(
        browser,
        "street",
        street_query,
        &city.id,
    )
    .await?;

    let street = select_item(streets, street_query, "улица")?;

    let houses = autocomplete(
        browser,
        "house",
        house_query,
        &street.id,
    )
    .await?;

    let house = select_item(houses, house_query, "дом")?;

    println!("Адрес: {}, {}, {}", city.label, street.label, house.label);

    search_address(browser, csrf, &city, &street, &house).await
}
