// El servidor de fleko.dev para lo que envía Fleko: qué admite, qué guarda y que se
// borra a los 90 días. Con una base SQLite en memoria que hace de D1; no sale nada de este equipo.
import { test, mock } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');
/** El recuento que hace Rust (`src/weekly.rs` comprueba que es este). */
const example = JSON.parse(read('tests/recuento.json'));
const report = 'INFORME DE FLEKO PARA SOPORTE\nFleko 2.0.0\n';

/** Lo justo de D1: `prepare`, `bind`, `run`, `first` y `batch`. */
function d1() {
  const sqlite = new DatabaseSync(':memory:');
  const prepare = (sql, values = []) => ({
    bind: (...next) => prepare(sql, next),
    run: async () => sqlite.prepare(sql).run(...values),
    first: async () => sqlite.prepare(sql).get(...values) ?? null,
  });
  return { prepare, batch: async (list) => { for (const s of list) await s.run(); }, all: (sql) => sqlite.prepare(sql).all().map((r) => ({ ...r })) };
}

let copies = 0;
/** Un servidor recién arrancado: lo que recuerda de una petición a otra empieza de cero. */
async function server(db = d1()) {
  const { default: worker } = await import(`./worker.js?${++copies}`);
  const env = { FLEKO_X: db, ASSETS: { fetch: async () => new Response('archivo') } };
  const ask = async (path, init) => {
    const waits = [];
    const response = await worker.fetch(new Request(`https://fleko.dev${path}`, init), env, { waitUntil: (p) => waits.push(p) });
    await Promise.all(waits);
    return response;
  };
  const post = (path, body, headers = {}) => {
    const text = typeof body === 'string' ? body : JSON.stringify(body);
    return ask(path, { method: 'POST', body: text, headers: { 'Content-Type': 'application/json', 'Content-Length': String(Buffer.byteLength(text)), 'CF-Connecting-IP': '203.0.113.7', 'User-Agent': 'Fleko', ...headers } });
  };
  return { db, env, ask, post };
}

test('un informe da un código y se guarda con el día, sin nada más', async () => {
  const { db, post } = await server();
  const response = await post('/api/informe', { texto: report });
  assert.equal(response.status, 201);
  const { codigo } = await response.json();
  assert.match(codigo, /^[2-9A-HJ-NP-Z]{4}-[2-9A-HJ-NP-Z]{4}$/);
  const [row] = db.all('SELECT * FROM informes');
  assert.deepEqual({ ...row, dia: '' }, { codigo, dia: '', texto: report });
  assert.match(row.dia, /^\d{4}-\d\d-\d\d$/);
  const other = await (await post('/api/informe', { texto: report })).json();
  assert.notEqual(other.codigo, codigo);
});

test('el recuento que hace Fleko entra tal cual', async () => {
  const { db, post } = await server();
  assert.equal((await post('/api/recuento', example)).status, 204);
  // Sin el registro de uso no lleva clips.
  const { clips: _, ...bare } = example;
  assert.equal((await post('/api/recuento', { ...bare, tareas: {}, errores: {} })).status, 204);
  const rows = db.all('SELECT * FROM recuentos');
  assert.deepEqual(Object.keys(rows[0]), ['dia', 'datos']);
  assert.deepEqual(JSON.parse(rows[0].datos), example);
  assert.equal(rows.length, 2);
});

test('nada de lo guardado dice quién lo mandó', async () => {
  const { db, post } = await server();
  await post('/api/recuento', example);
  await post('/api/informe', { texto: report });
  const all = JSON.stringify(['informes', 'recuentos', 'red_dias'].map((t) => db.all(`SELECT * FROM ${t}`)));
  assert.doesNotMatch(all, /203\.0\.113|User-Agent|\d\d:\d\d/);
});

test('lo que no manda Fleko no se guarda', async () => {
  const { db, post, ask } = await server();
  const bad = [
    { ...example, id: 'a1b2c3d4' },
    { ...example, version: 'C:\\Users\\alguien' },
    { ...example, grafica: 'NVIDIA GeForce RTX 5080' },
    { ...example, tareas: { ...example.tareas, 'partida.mp4': '1-2' } },
    { ...example, tareas: { recortar: 4 } },
    { ...example, errores: { 'Un Nombre': '1-2' } },
    { ...example, errores: Object.fromEntries(Array.from({ length: 21 }, (_, i) => [`e${i}`, '1-2'])) },
    { ...example, windows: undefined },
    { ...example, tareas: [] },
    {},
    [],
    null,
    'no es json',
  ];
  for (const body of bad) assert.equal((await post('/api/recuento', body)).status, 400, JSON.stringify(body));
  for (const body of [{ texto: 'spam' }, { texto: 3 }, { texto: report, correo: 'a@b.c' }, 'x']) {
    assert.equal((await post('/api/informe', body)).status, 400, JSON.stringify(body));
  }
  assert.equal((await post('/api/informe', { texto: report + 'x'.repeat(40000) })).status, 413);
  // Desde la página de otro, ni desde un formulario.
  assert.equal((await post('/api/recuento', example, { Origin: 'https://otra.example' })).status, 403);
  assert.equal((await post('/api/recuento', example, { 'Content-Type': 'text/plain' })).status, 403);
  // Y no se puede leer nada.
  for (const path of ['/api/informe', '/api/recuento']) assert.equal((await ask(path)).status, 405);
  assert.deepEqual([...db.all('SELECT * FROM informes'), ...db.all('SELECT * FROM recuentos')], []);
});

test('el informe más largo que hace Fleko cabe', async () => {
  const { post } = await server();
  const max = Number(/const REPORT_MAX: usize = ([\d_]+);/.exec(read('src/lib.rs'))[1].replaceAll('_', ''));
  // Todo eñes: dos bytes cada una.
  assert.equal((await post('/api/informe', { texto: report + 'ñ'.repeat(max - report.length) })).status, 201);
});

test('a los 90 días se borra, también con otras visitas', async () => {
  mock.timers.enable({ apis: ['Date'], now: new Date('2027-01-10T12:00:00Z') });
  try {
    const { db, env, post } = await server();
    await post('/api/informe', { texto: report });
    await post('/api/recuento', example);
    const counts = () => [db.all('SELECT * FROM informes').length, db.all('SELECT * FROM recuentos').length];
    const later = async (days) => {
      mock.timers.setTime(new Date('2027-01-10T12:00:00Z').getTime() + days * 86400000);
      // Quien mira la versión nueva también hace que se borre.
      const next = await server(db);
      assert.equal(await (await next.ask('/version.json')).text(), 'archivo');
    };
    await later(89);
    assert.deepEqual(counts(), [1, 1]);
    await later(90);
    assert.deepEqual(counts(), [0, 0]);
    assert.ok(env);
  } finally {
    mock.timers.reset();
  }
});

test('la limpieza se repite cada día aunque el servidor no se reinicie', async () => {
  mock.timers.enable({ apis: ['Date'], now: new Date('2027-01-10T12:00:00Z') });
  try {
    const { db, ask, post } = await server();
    await post('/api/recuento', example);
    mock.timers.setTime(new Date('2027-04-10T12:00:00Z').getTime());
    await ask('/version.json');
    assert.equal(db.all('SELECT * FROM recuentos').length, 0);
  } finally {
    mock.timers.reset();
  }
});

test('cada día cabe un número de informes', async () => {
  const { db, post } = await server();
  const from = (i) => ({ 'CF-Connecting-IP': `198.51.100.${i}` });
  for (let i = 0; i < 100; i++) assert.equal((await post('/api/informe', { texto: report }, from(i))).status, 201);
  assert.equal((await post('/api/informe', { texto: report }, from(200))).status, 503);
  // Los recuentos llevan su propia cuenta.
  assert.equal((await post('/api/recuento', example)).status, 204);
  assert.deepEqual(db.all('SELECT que, total FROM red_dias ORDER BY que'), [{ que: 'informe', total: 100 }, { que: 'recuento', total: 1 }]);
});

test('una sola conexión no gasta los informes de todos', async () => {
  const { db, post } = await server();
  const send = async (ip, path = '/api/informe', body = { texto: report }) => (await post(path, body, { 'CF-Connecting-IP': ip })).status;
  for (let i = 0; i < 5; i++) assert.equal(await send('203.0.113.7'), 201);
  assert.equal(await send('203.0.113.7'), 429);
  assert.equal(await send('203.0.113.8'), 201);
  // Los recuentos van aparte.
  assert.equal(await send('203.0.113.7', '/api/recuento', example), 204);
  // La misma casa con otra dirección IPv6.
  for (let i = 1; i <= 5; i++) assert.equal(await send(`2001:db8:1:2::${i}`), 201);
  assert.equal(await send('2001:db8:1:2:3:4:5:6'), 429);
  assert.equal(await send('2001:db8:1:3::1'), 201);
  // Lo rechazado no cuenta en el día de todos, ni queda nada de quién era.
  assert.deepEqual(db.all("SELECT total FROM red_dias WHERE que='informe'"), [{ total: 12 }]);
});

test('sin base de datos no se pierde en silencio: Fleko lo sabe', async () => {
  const { env, post, ask } = await server();
  env.FLEKO_X = undefined;
  assert.equal((await post('/api/informe', { texto: report })).status, 503);
  assert.equal((await ask('/version.json')).status, 200);
});

test('las rutas son las que usa Fleko', async () => {
  const rust = read('src/lib.rs');
  for (const path of ['/api/informe', '/api/recuento', '/version.json']) assert.ok(rust.includes(`"${path}"`), path);
});
