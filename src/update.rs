//! Las actualizaciones de la versión de la web: qué parche vale, dónde se guarda y cuándo se instala.
//!
//! `version.json` dice la versión, el tamaño y la suma del instalador, todo firmado con la clave de
//! Ketzer (`scripts/firmar-parche.mjs`). Quien entrara en la web o en las descargas no podría hacer
//! pasar por Fleko otro archivo, ni una versión por otra. Se comprueba al bajarlo y otra vez justo
//! antes de abrirlo. Cada versión se intenta una sola vez: si no se instala, se avisa y se baja a mano.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::process::Command;

use aws_lc_rs::digest::{Context, SHA256};
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

use crate::{Keep, NetSettings, http, newer};

/// La clave pública con la que se comprueba cada parche. La privada no está en el repositorio.
pub const KEY: &str = "61fadc06bed87efbc6d9d7f21435f19529518f5ad51a2125ca8463c7d8b97040";
/// Más grande que cualquier instalador de Fleko.
const SIZE_MAX: u64 = 300 * 1024 * 1024;
/// Con esto abre Windows a Fleko al encender el PC.
const BACKGROUND_FLAG: &str = "--background";

/// Un parche con la firma comprobada, o vacío.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Patch {
    pub version: String,
    size: u64,
    sha256: String,
    signature: String,
}

impl Patch {
    /// Lo que se firma. Igual que en `scripts/firmar-parche.mjs`.
    fn message(&self) -> String {
        format!(
            "fleko-parche\n{}\n{}\n{}\n",
            self.version, self.size, self.sha256
        )
    }

    fn is_signed(&self, key: &str) -> bool {
        let (Some(key), Some(signature)) = (unhex(key), unhex(&self.signature)) else {
            return false;
        };
        UnparsedPublicKey::new(&ED25519, key)
            .verify(self.message().as_bytes(), &signature)
            .is_ok()
    }

    pub fn file_name(&self) -> String {
        format!("Fleko_{}_x64-setup.exe", self.version)
    }

    /// El archivo es el que se firmó.
    fn matches(&self, path: &Path) -> bool {
        let sum = |mut file: File| {
            let mut sum = Hash(Context::new(&SHA256));
            io::copy(&mut file, &mut sum).ok()?;
            Some(hex(sum.0.finish().as_ref()))
        };
        fs::metadata(path).is_ok_and(|m| m.len() == self.size)
            && File::open(path).ok().and_then(sum).as_deref() == Some(self.sha256.as_str())
    }
}

struct Hash(Context);

impl io::Write for Hash {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// El parche que trae `version.json`, si está firmado y es posterior a `current`.
pub fn read(text: &str, key: &str, current: &str) -> Option<Patch> {
    let patch: Patch = serde_json::from_str(text).ok()?;
    let normal = newer(&patch.version, current)? == patch.version
        && patch
            .version
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.');
    (normal && (1..=SIZE_MAX).contains(&patch.size) && patch.is_signed(key)).then_some(patch)
}

/// El parche bajado que toca instalar: con las actualizaciones encendidas, posterior a esta versión y
/// sin intentar.
pub fn waiting<'a>(net: &'a NetSettings, current: &str) -> Option<&'a Patch> {
    let patch = &net.update_patch;
    (net.update && net.update_tried != patch.version && newer(&patch.version, current).is_some())
        .then_some(patch)
}

/// Lo baja a `folder`. Si se corta (también por `stop`) o no es el que se firmó, no deja nada.
pub fn download(downloads: &str, patch: &Patch, folder: &Path, stop: &dyn Fn() -> bool) -> bool {
    let whole = folder.join(patch.file_name());
    if patch.matches(&whole) {
        return true;
    }
    forget(folder);
    let part = folder.join("parche.part");
    let done = fs::create_dir_all(folder).is_ok()
        && File::create(&part).is_ok_and(|mut file| {
            http::download(
                downloads,
                &format!("/{}", patch.file_name()),
                patch.size,
                &mut file,
                stop,
            )
            .is_ok()
        })
        && patch.matches(&part)
        && fs::rename(&part, &whole).is_ok();
    if !done {
        let _ = fs::remove_file(&part);
    }
    done
}

/// Borra los parches bajados: solo los archivos que pone este módulo.
pub fn forget(folder: &Path) {
    let ours = |name: &str| {
        name == "parche.part" || (name.starts_with("Fleko_") && name.ends_with("_x64-setup.exe"))
    };
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_str().is_some_and(ours) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Cómo se abre el instalador: sin ventana, sin tocar los accesos directos y, si toca, abriendo Fleko
/// después. `/ARGS` va al final: se queda con todo lo que lo sigue.
fn installer_args(reopen: Option<&str>) -> Vec<String> {
    let mut args = vec!["/S".to_owned(), "/UPDATE".to_owned()];
    if let Some(flags) = reopen {
        args.push("/R".to_owned());
        if !flags.is_empty() {
            args.extend(["/ARGS".to_owned(), flags.to_owned()]);
        }
    }
    args
}

/// Al abrir Fleko se instala solo si no se ha pedido otra cosa, como un archivo del Explorador.
/// Devuelve con qué volver a abrirlo.
pub fn plain_start(args: &[String]) -> Option<&str> {
    match args {
        [] => Some(""),
        [flag] if flag == BACKGROUND_FLAG => Some(flag),
        _ => None,
    }
}

// ---- Instalarlo ----

/// Abre el instalador, tras volver a comprobarlo. `reopen`: con qué abrir Fleko al acabar.
///
/// Fleko lo llama al cerrarse, con todo ya cerrado, y al abrirse ([`plain_start`]) si el PC se apagó sin
/// cerrarlo. No mientras Windows se apaga: cortaría la instalación por la mitad.
pub fn install(
    settings: &impl Keep,
    key: &str,
    current: &str,
    folder: &Path,
    reopen: Option<&str>,
) -> bool {
    let net = settings.get();
    let Some(patch) = waiting(&net, current) else {
        return false;
    };
    let file = folder.join(patch.file_name());
    if !patch.is_signed(key) || !patch.matches(&file) {
        return false;
    }
    // Se apunta antes. Sin poder apuntarlo no se instala: si fallara, se intentaría en cada arranque.
    let version = patch.version.clone();
    settings.change(|s| s.update_tried = version).1
        && Command::new(file)
            .args(installer_args(reopen))
            .spawn()
            .is_ok()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::http::test_server::Server;
    use crate::tests::store;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
    use std::path::PathBuf;

    /// Un parche de `bytes` firmado con una clave de prueba, y esa clave.
    pub fn signed(version: &str, bytes: &[u8]) -> (Patch, String) {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let mut sum = Context::new(&SHA256);
        sum.update(bytes);
        let mut patch = Patch {
            version: version.into(),
            size: bytes.len() as u64,
            sha256: hex(sum.finish().as_ref()),
            signature: String::new(),
        };
        patch.signature = hex(pair.sign(patch.message().as_bytes()).as_ref());
        (patch, hex(pair.public_key().as_ref()))
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fleko-parche-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn only_a_newer_patch_signed_with_our_key_counts() {
        let (patch, key) = signed("2.0.1", b"parche");
        let json = |p: &Patch| serde_json::to_string(p).unwrap();
        assert_eq!(read(&json(&patch), &key, "2.0.0"), Some(patch.clone()));
        // Ni la misma versión, ni una anterior, ni con otra clave.
        assert_eq!(read(&json(&patch), &key, "2.0.1"), None);
        assert_eq!(read(&json(&patch), &key, "2.1.0"), None);
        assert_eq!(read(&json(&patch), KEY, "2.0.0"), None);
        // Cambiar cualquier cosa rompe la firma: también hacer pasar una versión por otra.
        let changes: [fn(&mut Patch); 4] = [
            |p| p.version = "2.0.2".into(),
            |p| p.size += 1,
            |p| p.sha256 = "0".repeat(64),
            |p| p.signature = "0".repeat(128),
        ];
        for change in changes {
            let mut other = patch.clone();
            change(&mut other);
            assert_eq!(read(&json(&other), &key, "2.0.0"), None, "{other:?}");
        }
        // Un `version.json` de solo aviso, o cualquier otra cosa, no trae parche.
        for text in [r#"{"version":"2.0.1"}"#, "", "[]", r#"{"version":7}"#] {
            assert_eq!(read(text, &key, "2.0.0"), None, "{text}");
        }
        // Una versión que se saldría de la carpeta, aunque estuviera firmada.
        let (odd, key) = signed("2.0.1-/../x", b"parche");
        assert_eq!(read(&json(&odd), &key, "2.0.0"), None);
    }

    /// Lo que firma `scripts/firmar-parche.mjs` (Node) vale aquí. Con la semilla de prueba.
    #[test]
    fn the_signing_script_and_fleko_understand_each_other() {
        let text = include_str!("../tests/parche-firmado.json");
        let (_, key) = signed("9.9.9", b"");
        let patch = read(text, &key, "2.0.0").expect("firma del guion");
        assert_eq!(patch, signed("9.9.9", b"parche de prueba\n").0);
    }

    #[test]
    fn the_real_key_is_a_key() {
        assert_eq!(unhex(KEY).map(|k| k.len()), Some(32));
    }

    #[test]
    fn a_download_is_kept_only_if_it_is_the_signed_file() {
        let (patch, _) = signed("2.0.1", b"parche");
        let folder = temp("bajar");
        // Otro contenido, uno más corto y uno más largo.
        for body in ["perche", "parch", "parche y algo"] {
            let server = Server::start(200, body);
            assert!(
                !download(&server.site, &patch, &folder, &|| false),
                "{body}"
            );
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 0, "{body}");
        }
        assert!(!download(
            &Server::start(404, "").site,
            &patch,
            &folder,
            &|| false
        ));
        let server = Server::start(200, "parche");
        assert!(!download(&server.site, &patch, &folder, &|| true));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        assert!(download(&server.site, &patch, &folder, &|| false));
        assert!(server.requests()[1].starts_with("GET /Fleko_2.0.1_x64-setup.exe "));
        assert_eq!(fs::read(folder.join(patch.file_name())).unwrap(), b"parche");
        // Ya está: no se baja otra vez.
        assert!(download(&server.site, &patch, &folder, &|| false));
        assert_eq!(server.requests().len(), 2);
        // Limpiar no toca nada que no sea suyo.
        fs::write(folder.join("otro.txt"), "x").unwrap();
        forget(&folder);
        let left: Vec<_> = fs::read_dir(&folder).unwrap().flatten().collect();
        assert_eq!(left.len(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_patch_waits_until_it_is_tried_once_or_turned_off() {
        let (patch, _) = signed("2.0.1", b"parche");
        let mut net = NetSettings {
            update_patch: patch,
            ..NetSettings::default()
        };
        assert!(waiting(&net, "2.0.0").is_some());
        assert!(waiting(&net, "2.0.1").is_none());
        net.update = false;
        assert!(waiting(&net, "2.0.0").is_none());
        net.update = true;
        net.update_tried = "2.0.1".into();
        assert!(waiting(&net, "2.0.0").is_none());
        assert!(waiting(&NetSettings::default(), "2.0.0").is_none());
    }

    #[test]
    fn only_the_signed_file_is_opened_and_only_once() {
        // El «instalador» de estas pruebas no es un programa: Windows no puede abrirlo.
        let (patch, key) = signed("2.0.1", b"parche");
        let folder = temp("instalar");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(patch.file_name());
        let net = NetSettings {
            update_patch: patch,
            ..NetSettings::default()
        };
        let settings = store(net.clone());
        // Sin archivo, cambiado después de bajarlo o con otra clave: ni se intenta.
        assert!(!install(&settings, &key, "2.0.0", &folder, None));
        fs::write(&file, "perche").unwrap();
        assert!(!install(&settings, &key, "2.0.0", &folder, None));
        fs::write(&file, "parche").unwrap();
        assert!(!install(&settings, KEY, "2.0.0", &folder, None));
        assert_eq!(settings.get(), net);
        // El firmado se intenta, y consta aunque falle.
        assert!(!install(&settings, &key, "2.0.0", &folder, None));
        assert_eq!(settings.get().update_tried, "2.0.1");
        assert!(waiting(&settings.get(), "2.0.0").is_none());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn it_reopens_as_it_was_opened() {
        assert_eq!(installer_args(None), ["/S", "/UPDATE"]);
        assert_eq!(installer_args(Some("")), ["/S", "/UPDATE", "/R"]);
        assert_eq!(
            installer_args(Some("--background")),
            ["/S", "/UPDATE", "/R", "/ARGS", "--background"]
        );
        let args = |list: &[&str]| list.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>();
        assert_eq!(plain_start(&[]), Some(""));
        assert_eq!(plain_start(&args(&["--background"])), Some("--background"));
        assert_eq!(plain_start(&args(&["C:\\v\\a.mp4"])), None);
        assert_eq!(plain_start(&args(&["--action", "trim", "a.mp4"])), None);
    }
}
