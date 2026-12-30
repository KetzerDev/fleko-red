//! Todo lo que Fleko envía o consulta por internet. Nada más de Fleko se conecta.
//!
//! - **Actualizaciones** ([`VERSION_FILE`] y [`DOWNLOADS`]): lee un archivo de fleko.dev una vez al día y
//!   compara aquí. Si hay versión nueva, baja su instalador, comprueba la firma y lo abre al cerrar
//!   Fleko. Solo en Windows y en la versión de la web, encendido con aviso. Las reglas, en `update.rs`.
//! - **Recuento semanal** ([`WEEKLY_PATH`]): tramos de uso, solo tras un sí y como mucho uno por semana.
//! - **Enviar informe** ([`REPORT_PATH`]): el texto que se ve en pantalla, al pulsar «Enviar».
//!
//! Aquí están las reglas y cuándo toca cada una; `weekly.rs` arma el recuento, `scrub.rs` quita rutas y
//! nombres, y `http.rs` es lo único que abre una conexión.

mod http;
pub mod scrub;
pub mod update;
pub mod weekly;

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Lo que Fleko recuerda en el equipo sobre la red. Las horas son segundos desde 1970 y no
/// salen de él. No hay ningún identificador.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetSettings {
    /// Actualizaciones: encendidas de serie, solo en la versión de la web.
    pub update: bool,
    /// Cuándo se contó en pantalla que existe. Hasta un día después no se conecta.
    pub update_told_at: u64,
    pub update_checked_at: u64,
    /// La versión que dijo fleko.dev; vacía, ninguna.
    pub update_latest: String,
    /// La versión cuyo aviso se cerró: no se vuelve a enseñar.
    pub update_dismissed: String,
    /// El parche bajado, que se instala al cerrar Fleko.
    pub update_patch: update::Patch,
    /// La última versión que se intentó instalar: cada una, una sola vez.
    pub update_tried: String,
    /// Recuento semanal: apagado hasta un sí.
    pub weekly: bool,
    /// Veces que se ha dicho que no. Con dos no se pregunta más.
    pub weekly_refusals: u8,
    pub weekly_refused_at: u64,
    pub weekly_sent_at: u64,
    /// Desde cuándo se usa Fleko, para el tramo de semanas del recuento. Se apunta con el sí.
    pub weekly_since: u64,
}

impl Default for NetSettings {
    fn default() -> Self {
        NetSettings {
            update: true,
            update_told_at: 0,
            update_checked_at: 0,
            update_latest: String::new(),
            update_dismissed: String::new(),
            update_patch: update::Patch::default(),
            update_tried: String::new(),
            weekly: false,
            weekly_refusals: 0,
            weekly_refused_at: 0,
            weekly_sent_at: 0,
            weekly_since: 0,
        }
    }
}

/// Dónde se guardan esos ajustes.
pub trait Keep {
    fn get(&self) -> NetSettings;
    /// Los cambia y los guarda, sin que nadie se cuele en medio. `false` si no se ha podido guardar.
    fn change<T>(&self, f: impl FnOnce(&mut NetSettings) -> T) -> (T, bool);
}

const SITE: &str = "https://fleko.dev";
/// De aquí salen los instaladores.
pub const DOWNLOADS: &str = "https://descargas.fleko.dev";
/// La última versión y, firmado, cuál es su instalador.
pub const VERSION_FILE: &str = "/version.json";
pub const WEEKLY_PATH: &str = "/api/recuento";
pub const REPORT_PATH: &str = "/api/informe";

const DAY: u64 = 86_400;
const WEEK: u64 = 7 * DAY;
/// «Pasado un mes como mínimo».
const MONTH: u64 = 31 * DAY;

/// Con dos noes no se vuelve a preguntar.
const LAST_REFUSAL: u8 = 2;
/// Lo que cabe en «¿Qué estabas haciendo?».
pub const NOTE_MAX: usize = 1000;
/// Tope del informe, para que el servidor lo admita siempre.
const REPORT_MAX: usize = 16_000;

// ---- Cuándo toca (puro) ----

/// Toca mirar la versión: está encendido, se contó hace al menos un día (da tiempo a apagarlo) y hace
/// otro de la última vez.
fn update_due(net: &NetSettings, now: u64) -> bool {
    net.update
        && net.update_told_at != 0
        && now >= net.update_told_at.saturating_add(DAY)
        && now >= net.update_checked_at.saturating_add(DAY)
}

fn weekly_due(net: &NetSettings, now: u64) -> bool {
    net.weekly && now >= net.weekly_sent_at.saturating_add(WEEK)
}

/// Toca preguntar por el recuento: nunca se ha contestado, o se dijo que no una vez hace un mes o más.
pub fn weekly_ask(net: &NetSettings, now: u64) -> bool {
    !net.weekly
        && match net.weekly_refusals {
            0 => true,
            1 => now >= net.weekly_refused_at.saturating_add(MONTH),
            _ => false,
        }
}

/// Un sí, desde la pregunta o desde Ajustes. `first`: el primer uso que consta en el registro.
pub fn weekly_yes(net: &mut NetSettings, first: Option<u64>, now: u64) {
    net.weekly = true;
    if net.weekly_since == 0 {
        net.weekly_since = first.unwrap_or(now);
    }
}

/// Un no. Apagarlo en Ajustes después de haber dicho que sí cuenta como el último: no se insiste.
pub fn weekly_no(net: &mut NetSettings, now: u64) {
    net.weekly_refusals = if net.weekly {
        LAST_REFUSAL
    } else {
        (net.weekly_refusals + 1).min(LAST_REFUSAL)
    };
    net.weekly = false;
    net.weekly_refused_at = now;
}

/// `2.0.1` en números. Cualquier otra cosa no es una versión; lo que siga a un guion no cuenta.
fn version_numbers(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('-').next()?.split('.');
    let mut number = || parts.next()?.parse::<u32>().ok();
    let version = [number()?, number()?, number()?];
    parts.next().is_none().then_some(version)
}

/// La versión que dice `version.json`.
fn read_version(text: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let numbers = version_numbers(json.get("version")?.as_str()?)?;
    Some(numbers.map(|n| n.to_string()).join("."))
}

/// La versión nueva que hay que contar, si es posterior a esta.
pub fn newer(latest: &str, current: &str) -> Option<String> {
    (version_numbers(latest)? > version_numbers(current)?).then(|| latest.to_owned())
}

/// Lo que se envía con «Enviar», entero: lo que la persona cuenta (sin rutas ni su nombre) y el
/// informe. La pantalla enseña este mismo texto.
pub fn report_message(report: &str, note: &str, private: &[&str]) -> String {
    let note: String = note.trim().chars().take(NOTE_MAX).collect();
    let mut text = String::new();
    if !note.is_empty() {
        text.push_str("== Qué estabas haciendo ==\n");
        text.push_str(&scrub::scrub(&note, private));
        text.push_str("\n\n");
    }
    text.push_str(report);
    text.chars().take(REPORT_MAX).collect()
}

/// El código que da el servidor: letras, cifras y guiones, nada más.
fn read_code(text: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let code = json.get("codigo")?.as_str()?;
    let plain = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-';
    ((4..=16).contains(&code.len()) && code.chars().all(plain)).then(|| code.to_owned())
}

/// A quién se conecta. El Fleko de verdad, a fleko.dev. Una copia de pruebas (con otro identificador)
/// nunca sale a internet: solo a un servidor de este mismo equipo, si lo dice `FLEKO_RED`.
pub fn site_for(identifier: &str, test: Option<&str>) -> Option<String> {
    if identifier == "dev.fleko.app" {
        return Some(SITE.to_owned());
    }
    let port: u16 = test?.strip_prefix("http://127.0.0.1:")?.parse().ok()?;
    Some(format!("http://127.0.0.1:{port}"))
}

// ---- Lo que toca, hecho ----

/// Con qué se actualiza esta copia.
pub struct Updating<'a> {
    /// Esta versión.
    pub current: &'a str,
    /// [`update::KEY`]. Las copias de pruebas llevan otra.
    pub key: &'a str,
    /// Dónde se guarda el parche. `None` si no la puso el instalador: solo se avisa.
    pub folder: Option<&'a Path>,
    /// Se está grabando o exportando: la descarga se corta.
    pub busy: &'a dyn Fn() -> bool,
}

/// Hace lo que toque ahora; Fleko lo llama cada hora. Con todo apagado no se conecta. `updating`: `None`
/// en Linux y en la copia de la Store, que no miran si hay versión nueva.
pub fn look(
    settings: &impl Keep,
    site: &str,
    updating: Option<&Updating>,
    now: u64,
    weekly_text: impl FnOnce(&NetSettings) -> String,
) {
    // Grabando o exportando no se baja nada: se mira dentro de una hora.
    if let Some(with) = updating.filter(|with| !(with.busy)()) {
        check_version(settings, site, now, with);
    }
    send_weekly(settings, site, now, weekly_text);
}

fn check_version(settings: &impl Keep, site: &str, now: u64, with: &Updating) {
    if !update_due(&settings.get(), now) {
        return;
    }
    // Si no se puede apuntar en disco, no se mira: al arrancar otra vez no constaría y se miraría en
    // cada arranque, no una vez al día.
    if !settings.change(|s| s.update_checked_at = now).1 {
        return;
    }
    // Sin conexión, mañana.
    let Ok(text) = http::get(site, VERSION_FILE) else {
        return;
    };
    let Some(version) = read_version(&text) else {
        return;
    };
    // Una copia de pruebas lo baja del mismo servidor de este equipo.
    let downloads = if site == SITE { DOWNLOADS } else { site };
    let tried = settings.get().update_tried;
    let patch = with.folder.and_then(|folder| {
        let patch = update::read(&text, with.key, with.current).filter(|p| p.version != tried);
        let patch = patch.filter(|p| update::download(downloads, p, folder, with.busy));
        if patch.is_none() {
            // Retirado, sin firmar o cortado: lo que hubiera bajado ya no vale.
            update::forget(folder);
        }
        patch
    });
    let cut = patch.is_none() && (with.busy)();
    settings.change(|s| {
        if cut {
            // Se ha empezado a grabar: otra vez en la próxima hora, no mañana.
            s.update_checked_at = 0;
        }
        s.update_latest = version;
        s.update_patch = patch.unwrap_or_default();
    });
}

/// Se apunta como enviado antes de enviarlo: si algo se corta a medias, falta un recuento; nunca
/// llegan dos en una semana.
fn send_weekly(
    settings: &impl Keep,
    site: &str,
    now: u64,
    text: impl FnOnce(&NetSettings) -> String,
) {
    if !weekly_due(&settings.get(), now) {
        return;
    }
    let (net, saved) = settings.change(|s| {
        // Otra vez, ya con los ajustes cogidos: la hora y un «Sí» pueden coincidir.
        let due = weekly_due(s, now);
        due.then(|| {
            s.weekly_sent_at = now;
            s.clone()
        })
    });
    // Sin poder apuntarlo en disco no sale: en el siguiente arranque no constaría y saldría otro.
    let Some(net) = net.filter(|_| saved) else {
        return;
    };
    if let Err(error) = http::post(site, WEEKLY_PATH, &text(&net))
        && !error.may_have_arrived
    {
        settings.change(|s| s.weekly_sent_at = tomorrow(now));
    }
}

/// La última vez que hay que poner para que vuelva a tocar dentro de un día.
fn tomorrow(now: u64) -> u64 {
    now.saturating_sub(WEEK - DAY)
}

/// Envía el informe y devuelve su código. Bloquea hasta que contesta el servidor.
pub fn send_report(site: &str, message: &str) -> Option<String> {
    let body = serde_json::json!({ "texto": message }).to_string();
    read_code(&http::post(site, REPORT_PATH, &body).ok()?)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn told() -> NetSettings {
        NetSettings {
            update_told_at: NOW - DAY,
            ..NetSettings::default()
        }
    }

    #[test]
    fn with_everything_off_nothing_is_ever_due() {
        let off = NetSettings {
            update: false,
            update_told_at: 1,
            ..NetSettings::default()
        };
        for now in [0, NOW, NOW + 10 * 365 * DAY, u64::MAX] {
            assert!(!update_due(&off, now) && !weekly_due(&off, now));
        }
        // Recién instalado tampoco: el recuento espera un sí y la versión, a que se cuente.
        let new = NetSettings::default();
        assert!(!update_due(&new, NOW) && !weekly_due(&new, NOW));
    }

    #[test]
    fn the_version_is_looked_up_a_day_after_telling_it_and_then_daily() {
        assert!(update_due(&told(), NOW));
        assert!(!update_due(&told(), NOW - 1));
        let checked = NetSettings {
            update_checked_at: NOW,
            ..told()
        };
        assert!(!update_due(&checked, NOW + DAY - 1));
        assert!(update_due(&checked, NOW + DAY));
    }

    #[test]
    fn after_a_no_it_asks_once_more_a_month_later_and_never_again() {
        let mut net = NetSettings::default();
        assert!(weekly_ask(&net, NOW));
        weekly_no(&mut net, NOW);
        assert!(!weekly_ask(&net, NOW));
        assert!(!weekly_ask(&net, NOW + 30 * DAY));
        assert!(weekly_ask(&net, NOW + MONTH));
        weekly_no(&mut net, NOW + MONTH);
        for later in [NOW + 2 * MONTH, NOW + 100 * MONTH, u64::MAX] {
            assert!(!weekly_ask(&net, later) && !weekly_due(&net, later));
        }
        // Se puede encender en Ajustes; al apagarlo no se vuelve a preguntar.
        weekly_yes(&mut net, None, NOW);
        assert!(weekly_due(&net, NOW) && !weekly_ask(&net, NOW));
        weekly_no(&mut net, NOW);
        assert!(!weekly_ask(&net, u64::MAX));
    }

    #[test]
    fn turning_it_off_after_a_yes_is_the_last_word() {
        let mut net = NetSettings::default();
        weekly_yes(&mut net, Some(NOW - WEEK), NOW);
        assert_eq!(net.weekly_since, NOW - WEEK);
        weekly_no(&mut net, NOW);
        assert!(!weekly_ask(&net, NOW + 2 * MONTH));
    }

    #[test]
    fn versions_are_compared_by_number_and_anything_else_is_ignored() {
        assert_eq!(newer("2.0.1", "2.0.0").as_deref(), Some("2.0.1"));
        assert_eq!(newer("2.0.10", "2.0.9").as_deref(), Some("2.0.10"));
        for latest in ["2.0.0", "1.9.9", "", "2.1", "2.0.1.1", "mala", "99.x.0"] {
            assert_eq!(newer(latest, "2.0.0"), None, "{latest}");
        }
        assert_eq!(
            read_version(r#"{ "version": "2.0.1" }"#).as_deref(),
            Some("2.0.1")
        );
        for text in [
            "",
            "<html>",
            "{}",
            r#"{"version":2}"#,
            r#"{"version":"<b>9.9.9</b>"}"#,
        ] {
            assert_eq!(read_version(text), None, "{text}");
        }
    }

    #[test]
    fn the_message_has_the_note_without_paths_or_names_and_a_limit() {
        let message = report_message(
            "INFORME\n",
            "  Soy Ana y abrí \"C:\\Users\\Ana\\a.mp4\"  ",
            &["Ana"],
        );
        assert_eq!(
            message,
            "== Qué estabas haciendo ==\nSoy <privado> y abrí \"<ruta>\"\n\nINFORME\n"
        );
        assert_eq!(report_message("INFORME\n", "  ", &[]), "INFORME\n");
        let long = report_message(&"ñ".repeat(REPORT_MAX), &"a".repeat(5000), &[]);
        assert_eq!(long.chars().count(), REPORT_MAX);
        assert_eq!(
            long.matches('a').count(),
            NOTE_MAX + "haciendo estabas".matches('a').count()
        );
    }

    #[test]
    fn the_code_is_only_letters_and_numbers() {
        assert_eq!(
            read_code(r#"{"codigo":"K7QM-3XWP"}"#).as_deref(),
            Some("K7QM-3XWP")
        );
        for text in ["", "{}", r#"{"codigo":"<b>"}"#, r#"{"codigo":""}"#] {
            assert_eq!(read_code(text), None, "{text}");
        }
    }

    #[test]
    fn a_test_copy_never_goes_to_the_internet() {
        assert_eq!(site_for("dev.fleko.app", None).as_deref(), Some(SITE));
        // El de verdad no hace caso a la variable.
        assert_eq!(
            site_for("dev.fleko.app", Some("http://127.0.0.1:1")).as_deref(),
            Some(SITE)
        );
        assert_eq!(site_for("dev.fleko.pruebas", None), None);
        assert_eq!(
            site_for("dev.fleko.pruebas", Some("http://127.0.0.1:8788")).as_deref(),
            Some("http://127.0.0.1:8788")
        );
        for other in [
            SITE,
            "http://127.0.0.1:80@fleko.dev",
            "http://192.168.1.2:80",
        ] {
            assert_eq!(site_for("dev.fleko.pruebas", Some(other)), None, "{other}");
        }
    }

    // ---- Con un servidor de este equipo ----

    use super::http::test_server::Server;

    /// Unos ajustes en memoria. `saves`: si dice que los ha podido guardar.
    pub struct Memory {
        net: std::sync::Mutex<NetSettings>,
        saves: bool,
    }

    impl Keep for Memory {
        fn get(&self) -> NetSettings {
            self.net.lock().unwrap().clone()
        }

        fn change<T>(&self, f: impl FnOnce(&mut NetSettings) -> T) -> (T, bool) {
            (f(&mut self.net.lock().unwrap()), self.saves)
        }
    }

    pub fn store(net: NetSettings) -> Memory {
        Memory {
            net: std::sync::Mutex::new(net),
            saves: true,
        }
    }

    /// Una copia que no puso el instalador: solo avisa.
    fn look_at(store: &Memory, site: &str, now: u64) {
        look_with(store, site, now, "", None, &|| false);
    }

    fn look_with(
        store: &Memory,
        site: &str,
        now: u64,
        key: &str,
        folder: Option<&Path>,
        busy: &dyn Fn() -> bool,
    ) {
        let with = Updating {
            current: "2.0.0",
            key,
            folder,
            busy,
        };
        look(store, site, Some(&with), now, |_| "{}".to_owned());
    }

    #[test]
    fn with_everything_off_there_is_not_a_single_connection() {
        let server = Server::start(200, r#"{"version":"9.9.9"}"#);
        let store = store(NetSettings {
            update: false,
            update_told_at: 1,
            ..NetSettings::default()
        });
        for week in 0..60 {
            look_at(&store, &server.site, NOW + week * WEEK);
        }
        assert_eq!(server.requests(), Vec::<String>::new());
    }

    #[test]
    fn what_cannot_be_written_down_is_not_sent() {
        let server = Server::start(200, r#"{"version":"2.0.1"}"#);
        // Como con el disco lleno o unos ajustes de solo lectura.
        let store = Memory {
            saves: false,
            ..store(NetSettings {
                weekly: true,
                ..told()
            })
        };
        for hour in 0..=7 * 24 {
            look_at(&store, &server.site, NOW + hour * 3600);
        }
        assert_eq!(server.requests(), Vec::<String>::new());
    }

    #[test]
    fn with_everything_on_there_is_a_look_a_day_and_a_count_a_week() {
        let server = Server::start(200, r#"{"version":"2.0.1"}"#);
        let store = store(NetSettings {
            weekly: true,
            ..told()
        });
        // Cada hora durante una semana y la primera hora de la siguiente.
        for hour in 0..=7 * 24 {
            look_at(&store, &server.site, NOW + hour * 3600);
        }
        let requests = server.requests();
        let count = |start: &str| requests.iter().filter(|r| r.starts_with(start)).count();
        assert_eq!(count("GET /version.json "), 8);
        assert_eq!(count("POST /api/recuento "), 2);
        assert_eq!(requests.len(), 10);
        assert_eq!(store.get().update_latest, "2.0.1");
    }

    #[test]
    fn a_failure_waits_for_a_day_and_not_for_an_hour() {
        // Un servidor que no lo admite: no se ha contado.
        let server = Server::start(503, "");
        let store = store(NetSettings {
            weekly: true,
            ..told()
        });
        for hour in 0..=24 {
            look_at(&store, &server.site, NOW + hour * 3600);
        }
        assert_eq!(server.requests().len(), 4);
        assert_eq!(store.get().update_latest, "");
    }

    #[test]
    fn a_copy_from_the_store_never_looks_for_a_version() {
        let server = Server::start(200, r#"{"version":"9.9.9"}"#);
        look(&store(told()), &server.site, None, NOW, |_| "{}".to_owned());
        assert_eq!(server.requests(), Vec::<String>::new());
    }

    #[test]
    fn a_patch_is_downloaded_once_and_thrown_away_if_it_is_withdrawn() {
        let (patch, key) = update::tests::signed("2.0.1", b"parche");
        let offer = serde_json::to_string(&patch).unwrap();
        let store = store(told());
        let folder = std::env::temp_dir().join(format!("fleko-red-parche-{}", std::process::id()));
        let file = folder.join(patch.file_name());
        let good = Server::start_with(
            200,
            vec![("/version.json", offer), ("/Fleko_", "parche".into())],
        );
        let look = |site: &str, day: u64, busy: &dyn Fn() -> bool| {
            look_with(&store, site, NOW + day * DAY, &key, Some(&folder), busy);
        };
        // Grabando, ni se mira.
        look(&good.site, 0, &|| true);
        assert_eq!(good.requests(), Vec::<String>::new());
        // Se empieza a grabar a media descarga: no queda nada y se vuelve a mirar sin esperar a mañana.
        let asked = std::cell::Cell::new(0);
        look(&good.site, 0, &|| asked.replace(asked.get() + 1) > 0);
        assert!(!file.exists());
        assert_eq!(store.get().update_checked_at, 0);
        look(&good.site, 0, &|| false);
        look(&good.site, 1, &|| false);
        assert!(file.exists());
        assert_eq!(store.get().update_patch, patch);
        let downloads = good.requests();
        let downloads = downloads.iter().filter(|r| r.starts_with("GET /Fleko_"));
        // La cortada y la buena.
        assert_eq!(downloads.count(), 2);
        // Se retira: la web vuelve a decir la versión de antes.
        let back = Server::start(200, r#"{"version":"2.0.0"}"#);
        look(&back.site, 2, &|| false);
        assert!(!file.exists());
        assert!(update::waiting(&store.get(), "2.0.0").is_none());
        assert_eq!(newer(&store.get().update_latest, "2.0.0"), None);
        // Intentada y fallida: se avisa, pero no se baja otra vez.
        store.change(|s| s.update_tried = "2.0.1".into());
        look(&good.site, 3, &|| false);
        assert!(!file.exists());
        assert_eq!(store.get().update_latest, "2.0.1");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_count_cut_halfway_is_not_sent_twice() {
        // Lo recibe y se corta sin contestar: puede haber llegado.
        let server = Server::start(0, "");
        let store = store(NetSettings {
            weekly: true,
            ..NetSettings::default()
        });
        for hour in 0..7 * 24 {
            look_at(&store, &server.site, NOW + hour * 3600);
        }
        assert_eq!(server.requests().len(), 1);
    }
}
