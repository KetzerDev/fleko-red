# Fleko: la red

*[English](README.en.md)*

[Fleko](https://fleko.dev) graba clips, recorta y comprime vídeos en tu PC. Aquí está el código de todo lo que envía o consulta por internet, y el del servidor que lo recibe.

| Qué | Cuándo | Qué lleva |
| --- | --- | --- |
| Informe | Solo al pulsar «Enviar» | El texto que ves en pantalla |
| Recuento semanal | Solo si dices que sí | [Esto](tests/recuento.json), en tramos y sin identificador |
| Actualizaciones automáticas | Una vez al día, solo en Windows y si instalaste desde la web; se pueden apagar | Nada: lee la última versión y, si es nueva, baja su instalador firmado |

Tus vídeos, clips y voces no salen de tu PC si tú no los mandas.

El servidor guarda el contenido y el día, y lo borra a los 90 días. No guarda la IP, aunque Cloudflare, que lo aloja, la recibe al conectarse.

En Windows, la ventana de Fleko se dibuja con WebView2, una pieza de Microsoft que puede conectarse a Microsoft por su cuenta. Fleko no le da tus vídeos ni tus datos para enviarlos.

## Dónde mirar

- `src/lib.rs`: las reglas y cuándo toca cada cosa.
- `src/update.rs`: qué actualización vale, cómo se comprueba y cuándo se instala.
- `src/weekly.rs`: qué lleva el recuento.
- `src/scrub.rs`: qué se borra de lo que escribes en un informe.
- `src/http.rs`: lo único que abre una conexión.
- `servidor/worker.js`: qué admite el servidor, qué guarda y cuándo lo borra.
- `scripts/firmar-parche.mjs`: cómo se firma una actualización. La clave privada no está aquí.

Fleko 2.0 lleva estas mismas reglas dentro de su propio código. Este repositorio las saca aparte para que se puedan leer y probar; la aplicación aún no lo usa como biblioteca.

## Probarlo

```
cargo test
node --test servidor/worker.test.mjs tests/parche.test.mjs
```

Hace falta Rust 1.88 o posterior y Node 24. Las pruebas no salen a internet.

## Licencia

[GPL-3.0](LICENSE). El nombre Fleko y su logotipo no entran en la licencia: si publicas tu versión, ponle otro nombre.
