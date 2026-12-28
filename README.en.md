# Fleko: the network code

*[Español](README.md)*

[Fleko](https://fleko.dev) records clips, trims and compresses videos on your PC. This is the code for everything it sends or looks up online, and for the server that receives it.

| What | When | What it contains |
| --- | --- | --- |
| Report | Only when you press “Send” | The text you see on screen |
| Weekly count | Only if you say yes | [This](tests/recuento.json), in ranges and with no identifier |
| New version notice | Once a week, if you installed from the website; you can turn it off | Nothing: it reads a version number |

Your videos, clips and voice never leave your PC unless you send them.

The server keeps the content and the day, and deletes them after 90 days. It does not store the IP address, although Cloudflare, which hosts it, receives it when you connect.

On Windows, Fleko's window is drawn with WebView2, a Microsoft component that may connect to Microsoft on its own. Fleko does not give it your videos or data to send.

## Where to look

- `src/lib.rs`: the rules, and when each thing is due.
- `src/weekly.rs`: what the count contains.
- `src/scrub.rs`: what is removed from what you write in a report.
- `src/http.rs`: the only file that opens a connection.
- `servidor/worker.js`: what the server accepts, what it keeps and when it deletes it.

Fleko 2.0 carries these same rules in its own code. This repository sets them apart so they can be read and tested; the app does not use it as a library yet.

Comments in the code are in Spanish.

## Try it

```
cargo test
node --test servidor/worker.test.mjs
```

You need Rust 1.88 or later and Node 24. The tests never go online.

## License

[GPL-3.0](LICENSE). The Fleko name and logo are not covered by it: if you publish your own version, give it another name.
