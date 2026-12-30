//! Lo que se borra de lo que escribe la persona antes de enseñarlo y enviarlo.

/// Quita de un texto libre (los mensajes de pánico) todo lo que pueda llevar
/// datos de la persona: rutas (de unidad, de red o con `/`, aunque lleven espacios
/// o paréntesis: se corta hasta las comillas o el final de la línea; el apóstrofo de
/// «O'Brien» no es una comilla) y después los
/// nombres dados (`private`: usuario, equipo, carpeta personal). Función pura.
pub fn scrub(text: &str, private: &[&str]) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut clean = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let drive = i + 2 < chars.len()
            && chars[i].is_ascii_alphabetic()
            && chars[i + 1] == ':'
            && matches!(chars[i + 2], '\\' | '/')
            && (i == 0 || !chars[i - 1].is_alphanumeric());
        let unc = i + 1 < chars.len() && chars[i] == '\\' && chars[i + 1] == '\\';
        // Una barra que no va entre dos palabras («y/o», «km/h») empieza una ruta: tras un espacio,
        // comillas, `=`, `:`, `[`, `~`, otra barra (`file:///home/…`, `//servidor/…`)…
        let unix = chars[i] == '/'
            && i + 1 < chars.len()
            && (chars[i + 1].is_alphanumeric() || matches!(chars[i + 1], '.' | '_' | '('))
            && (i == 0 || !chars[i - 1].is_alphanumeric());
        // `Vídeos\boda.mp4`, `%USERPROFILE%\…`: de una ruta relativa queda, como mucho, el principio.
        let relative = chars[i] == '\\' && chars.get(i + 1).is_some_and(|c| !c.is_whitespace());
        if drive || unc || unix || relative {
            clean.push_str("<ruta>");
            while i < chars.len() && !ends_path(&chars, i) {
                i += 1;
            }
            continue;
        }
        clean.push(chars[i]);
        i += 1;
    }
    for word in private.iter().filter(|w| w.chars().count() >= 2) {
        clean = replace_ignore_case(&clean, word, "<privado>");
    }
    clean
}

fn ends_path(chars: &[char], i: usize) -> bool {
    let letter_next = chars.get(i + 1).is_some_and(|c| c.is_alphanumeric());
    matches!(chars[i], '"' | '\n' | '`' | '»') || (chars[i] == '\'' && !letter_next)
}

fn replace_ignore_case(text: &str, word: &str, with: &str) -> String {
    let needle: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
    // Cada letra en minúsculas con el sitio de la original: algunas cambian de tamaño al pasarlas
    // (İ, ẞ, el signo kelvin) y no se puede buscar en un texto y cortar en el otro.
    let mut lower: Vec<(char, usize, usize)> = Vec::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        lower.extend(c.to_lowercase().map(|l| (l, at, at + c.len_utf8())));
    }
    let mut out = String::with_capacity(text.len());
    let (mut last, mut i) = (0, 0);
    while !needle.is_empty() && i + needle.len() <= lower.len() {
        let found = lower[i..i + needle.len()]
            .iter()
            .map(|l| l.0)
            .eq(needle.iter().copied());
        if found && lower[i].1 >= last {
            out.push_str(&text[last..lower[i].1]);
            out.push_str(with);
            last = lower[i + needle.len() - 1].2;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    out.push_str(&text[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_names_do_not_get_through() {
        let text = scrub(
            "Soy Ana: \"D:\\Mis vídeos (1)\\a.mp4\" y /home/ana/b.mp4",
            &["Ana"],
        );
        assert_eq!(text, "Soy <privado>: \"<ruta>\" y <ruta>");
        assert_eq!(scrub(r"\\equipo\cosas", &[]), "<ruta>");
        assert_eq!(scrub("se paró al 50 %", &["Ana"]), "se paró al 50 %");
    }

    /// Rutas que no van detrás de un espacio, y nombres junto a letras que cambian de tamaño al
    /// pasarlas a minúsculas.
    #[test]
    fn paths_after_a_sign_and_names_next_to_odd_letters_are_removed_too() {
        let private = ["Teresa"];
        for text in [
            "falla con file:///home/teresa/Vídeos/boda.mp4",
            "ffmpeg: input=/home/teresa/Vídeos/boda.mp4",
            "error:/home/teresa/boda.mp4: No such file",
            "[/home/teresa/boda.mp4] roto",
            "falla con ~/Vídeos/boda.mp4",
            "falla con //nas/fotos/boda.mp4",
            "soy TERESA, de İstanbul",
            "İ teresaé ẞ",
        ] {
            let clean = scrub(text, &private);
            for bad in ["eresa", "ERESA", "boda", "/home", "nas"] {
                assert!(!clean.contains(bad), "«{bad}» en «{clean}»");
            }
        }
        // Con apóstrofo, relativas y carpetas ocultas.
        for text in [
            r"C:\Users\O'Teresa\Videos\boda.mp4",
            r"falla C:\Users\tere\Cumple d'en Pau\boda.mp4",
            r"%USERPROFILE%\Videos\boda.mp4",
            r"..\nas\boda.mp4",
            r"\Users\teresa\boda.mp4",
            "~/.config/fleko/boda.json",
            "/_nas/boda.mp4",
        ] {
            let clean = scrub(text, &private);
            for bad in ["eresa", "boda", "Pau", "nas", "Users"] {
                assert!(!clean.contains(bad), "«{bad}» en «{clean}»");
            }
        }
        // Lo que sigue a una ruta entre comillas simples se conserva.
        let quoted = r"no abre 'C:\v\a.mp4' desde ayer";
        assert_eq!(scrub(quoted, &private), "no abre '<ruta>' desde ayer");
        // Una barra entre palabras no es una ruta.
        let plain = "a 60 km/h y/o 24/7, con 1/2 de calidad";
        assert_eq!(scrub(plain, &private), plain);
    }
}
