# Fleko: la red

*[English](README.en.md)*

[Fleko](https://fleko.dev) graba clips, recorta y comprime vídeos en tu PC. Aquí está el código de todo lo que envía o consulta por internet, y el del servidor que lo recibe. El resto de la aplicación es gratis, pero su código no es público.

| Qué | Cuándo | Qué lleva |
| --- | --- | --- |
| Informe | Solo al pulsar «Enviar» | El texto que ves en pantalla |
| Recuento semanal | Solo si dices que sí | [Esto](tests/recuento.json), en tramos y sin identificador |
| Actualizaciones automáticas | Una vez al día, solo en Windows y si instalaste desde la web; se pueden apagar | Nada: lee la última versión y, si es nueva, baja su instalador firmado |

Tus vídeos, clips y voces no salen de tu PC si tú no los mandas.

El servidor guarda el contenido y el día, y lo borra a los 90 días. Las copias de seguridad de Cloudflare, que lo aloja, pueden conservarlo hasta 30 días más. Después solo queda cuántos llegaron cada día. No guarda la IP, aunque Cloudflare la recibe al conectarse.

En Windows, la ventana de Fleko se dibuja con WebView2, una pieza de Microsoft que puede conectarse a Microsoft por su cuenta. Fleko no le da tus vídeos ni tus datos para enviarlos.

## Dónde mirar

- `src/lib.rs`: las reglas y cuándo toca cada cosa.
- `src/update.rs`: qué actualización vale, cómo se comprueba y cuándo se instala.
- `src/weekly.rs`: qué lleva el recuento.
- `src/scrub.rs`: qué se borra de lo que escribes en un informe.
- `src/http.rs`: lo único que abre una conexión.
- `servidor/worker.js`: qué admite el servidor, qué guarda y cuándo lo borra.
- `scripts/firmar-parche.mjs`: cómo se firma una actualización. La clave privada no está aquí.

Fleko 2.0 lleva estas mismas reglas dentro de su propio código. Este repositorio las saca aparte para que se puedan leer y probar; la aplicación aún no lo usa como biblioteca. Lo que se corrige aquí llega a Fleko en una versión posterior.

## Probarlo

```
cargo test
node --test servidor/worker.test.mjs tests/parche.test.mjs
```

Hace falta Rust 1.88 o posterior y Node 24. Las pruebas no salen a internet; `cargo` sí baja las dependencias la primera vez.

## Colaborar

Puedes abrir un *issue* o un *pull request*, en español o en inglés. Tu cambio sigue siendo tuyo y se publica con la misma licencia que el resto. Si se acepta, puede acabar dentro de Fleko.

Los fallos de seguridad, por correo: [SECURITY.md](SECURITY.md).

Contacto: [soporte@fleko.dev](mailto:soporte@fleko.dev)

## Licencia

© 2026 Ketzer. [MPL-2.0](LICENSE): puedes usar este código, cambiarlo y meterlo en otro programa, aunque sea cerrado. Si lo distribuyes, estos archivos y los cambios que les hagas tienen que seguir siendo públicos, con esta misma licencia; el resto de tu programa, no.

El nombre Fleko y su logotipo no entran en la licencia. Si publicas tu versión, ponle otro nombre y usa tu propio servidor y tu propia clave.
