//! El recuento semanal: qué lleva, en tramos. Puro. No hay identificador, ni nombres de archivos, de
//! juegos o de la persona, ni el modelo de la gráfica. El servidor solo guarda estos mismos campos
//! (`servidor/worker.js`).

use std::collections::BTreeMap;

use serde::Serialize;

use super::WEEK;

/// Lo que Fleko apunta en el equipo, reducido a lo que mira el recuento.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Una tarea: `kind` es `trim`, `compress`…; `result`, `done`, `cancelled` o la clave del error.
    Task {
        at: u64,
        kind: String,
        result: String,
    },
    /// Un clip guardado, o la clave de por qué no.
    Clip { at: u64, error: Option<String> },
    /// Fleko ha fallado por dentro.
    Panic { at: u64 },
    /// Arranque; `unclean`: la vez anterior no se cerró bien.
    Start { at: u64, unclean: bool },
}

fn event_at(event: &Event) -> u64 {
    match event {
        Event::Task { at, .. }
        | Event::Clip { at, .. }
        | Event::Panic { at }
        | Event::Start { at, .. } => *at,
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Weekly {
    version: String,
    /// `store` o `web`.
    canal: &'static str,
    windows: &'static str,
    grafica: &'static str,
    semanas_de_uso: &'static str,
    /// Clips guardados. Sin registro de uso no se sabe, y no va.
    #[serde(skip_serializing_if = "Option::is_none")]
    clips: Option<&'static str>,
    /// Tareas que han salido bien.
    tareas: BTreeMap<&'static str, &'static str>,
    /// Claves de error de Fleko (`queue.error.disk_full`).
    errores: BTreeMap<String, &'static str>,
}

/// Claves de error que caben en un recuento.
const ERRORS_MAX: usize = 20;

/// El recuento de los últimos siete días. `events`: el registro de uso, si está encendido.
pub fn count(
    version: &str,
    store: bool,
    // `10`, `11` o `linux`.
    windows: &'static str,
    gpus: &[String],
    events: Option<&[Event]>,
    since: u64,
    now: u64,
) -> Weekly {
    let recent = events
        .unwrap_or_default()
        .iter()
        .filter(|e| event_at(e).saturating_add(WEEK) > now);
    let mut clips = 0;
    let mut tasks: BTreeMap<&'static str, u32> = BTreeMap::new();
    let mut errors: BTreeMap<String, u32> = BTreeMap::new();
    let mut failed = |key: &str| {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "._".contains(c);
        let key = if key.len() <= 60 && key.chars().all(plain) {
            key
        } else {
            "otro"
        };
        *errors.entry(key.to_owned()).or_default() += 1;
    };
    for event in recent {
        match event {
            Event::Task { kind, result, .. } if result == "done" => {
                *tasks.entry(task_name(kind)).or_default() += 1;
            }
            Event::Task { result, .. } if result != "cancelled" => failed(result),
            Event::Clip { error: None, .. } => clips += 1,
            Event::Clip { error: Some(e), .. } => failed(e),
            Event::Panic { .. } => failed("fallo_interno"),
            Event::Start { unclean: true, .. } => failed("cierre_inesperado"),
            _ => {}
        }
    }
    Weekly {
        version: version.to_owned(),
        canal: if store { "store" } else { "web" },
        windows,
        grafica: brand(gpus),
        semanas_de_uso: weeks_bucket(now.saturating_sub(since) / WEEK),
        clips: events.map(|_| count_bucket(clips)),
        tareas: tasks
            .into_iter()
            .map(|(k, n)| (k, count_bucket(n)))
            .collect(),
        errores: errors
            .into_iter()
            .take(ERRORS_MAX)
            .map(|(k, n)| (k, count_bucket(n)))
            .collect(),
    }
}

/// El primer uso que consta en el registro.
pub fn first_use(events: &[Event]) -> Option<u64> {
    events.iter().map(event_at).min()
}

/// El nombre de cada tarea en el recuento (`TaskRequest::kind`).
fn task_name(kind: &str) -> &'static str {
    match kind {
        "trim" | "trim_segments" => "recortar",
        "compress" | "compress_cut" => "comprimir",
        "convert" => "convertir",
        "extract" => "extraer",
        "mute" | "replace_audio" | "add_music" | "audio_picture" => "audio",
        "join" => "unir",
        "rotate" => "rotar",
        "edit" => "avanzado",
        _ => "otra",
    }
}

/// Solo la marca. Con varias, la que suele llevar el trabajo.
fn brand(gpus: &[String]) -> &'static str {
    let has = |word: &str| gpus.iter().any(|g| g.to_lowercase().contains(word));
    if has("nvidia") {
        "NVIDIA"
    } else if has("amd") || has("radeon") {
        "AMD"
    } else if has("intel") {
        "Intel"
    } else {
        "otra"
    }
}

fn count_bucket(n: u32) -> &'static str {
    match n {
        0 => "0",
        1..=2 => "1-2",
        3..=10 => "3-10",
        11..=50 => "11-50",
        51..=200 => "51-200",
        _ => ">200",
    }
}

fn weeks_bucket(weeks: u64) -> &'static str {
    match weeks {
        0 => "0",
        1..=4 => "1-4",
        5..=12 => "5-12",
        13..=26 => "13-26",
        27..=52 => "27-52",
        _ => ">52",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn task(at: u64, kind: &str, result: &str) -> Event {
        Event::Task {
            at,
            kind: kind.into(),
            result: result.into(),
        }
    }

    fn clip(error: Option<&str>) -> Event {
        Event::Clip {
            at: NOW,
            error: error.map(str::to_owned),
        }
    }

    fn week() -> Vec<Event> {
        let mut events = vec![
            // De la semana anterior: no cuenta.
            task(NOW - WEEK, "rotate", "done"),
            task(NOW, "compress", "done"),
            task(NOW, "edit", "done"),
            task(NOW, "trim", "cancelled"),
            clip(Some("clips.error.start_failed")),
        ];
        events.extend((0..4).map(|_| task(NOW - 5, "trim_segments", "done")));
        events.extend((0..12).map(|_| clip(None)));
        events
    }

    /// El mismo ejemplo que acepta el servidor en `servidor/worker.test.mjs`.
    #[test]
    fn the_count_is_the_example_the_server_takes() {
        let count = count(
            "2.0.0",
            true,
            "11",
            &["NVIDIA GeForce RTX 5080".into()],
            Some(&week()),
            NOW - 6 * WEEK,
            NOW,
        );
        let made = serde_json::to_value(&count).unwrap();
        let example: serde_json::Value =
            serde_json::from_str(include_str!("../tests/recuento.json")).unwrap();
        assert_eq!(made, example);
    }

    #[test]
    fn nothing_that_points_at_someone_gets_in() {
        let events = [
            task(NOW, r"C:\Users\Ana", r"C:\Users\Ana\a.mp4"),
            Event::Panic { at: NOW },
            Event::Start {
                at: NOW,
                unclean: true,
            },
        ];
        let count = count("2.0.0", false, "11", &[], Some(&events), NOW, NOW);
        let text = serde_json::to_string(&count).unwrap();
        for bad in ["Ana", "Users", "mp4", "1800000000"] {
            assert!(!text.contains(bad), "«{bad}» en {text}");
        }
        assert_eq!(count.canal, "web");
        assert_eq!(count.grafica, "otra");
        assert_eq!(count.semanas_de_uso, "0");
        assert_eq!(
            count.errores.keys().collect::<Vec<_>>(),
            ["cierre_inesperado", "fallo_interno", "otro"]
        );
    }

    #[test]
    fn without_the_usage_log_there_is_no_usage() {
        let count = count("2.0.0", false, "11", &[], None, NOW, NOW);
        assert_eq!(count.clips, None);
        assert!(count.tareas.is_empty() && count.errores.is_empty());
    }

    #[test]
    fn numbers_go_in_ranges() {
        let all = [0, 1, 3, 11, 51, 201].map(count_bucket);
        assert_eq!(all, ["0", "1-2", "3-10", "11-50", "51-200", ">200"]);
        let all = [0, 4, 5, 13, 27, 53].map(weeks_bucket);
        assert_eq!(all, ["0", "1-4", "5-12", "13-26", "27-52", ">52"]);
        assert_eq!(brand(&["Intel(R) UHD".into(), "NVIDIA X".into()]), "NVIDIA");
        assert_eq!(brand(&["AMD Radeon(TM) Graphics".into()]), "AMD");
    }
}
