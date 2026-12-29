// El buzón de fleko.dev para Cloudflare: lo que recibe de Fleko, qué admite y cuándo lo borra.
// Necesita una base D1 llamada FLEKO_X. No actives los registros de Workers: guardarían la IP.

// ---- Lo que envía Fleko 2.0 ----
// El informe que alguien manda al pulsar «Enviar» y el recuento semanal de quien dijo que sí. De cada
// uno se guarda el día y su contenido: ni la IP, ni la hora, ni qué programa pregunta. No hay ninguna
// ruta para leerlos: se miran en la consola de D1.
const KEEP_DAYS = 90;
const COUNTS = ["1-2","3-10","11-50","51-200",">200"];
const ONE_OF = {
  canal: ["store","web"],
  windows: ["10","11","linux"],
  grafica: ["NVIDIA","AMD","Intel","otra"],
  semanas_de_uso: ["0","1-4","5-12","13-26","27-52",">52"],
  clips: [undefined,"0",...COUNTS]
};
const TASKS = ["recortar","comprimir","convertir","extraer","audio","unir","rotar","avanzado","otra"];
// `bytes`: lo más que puede ocupar uno. `perDay`: cuántos caben al día, para que nadie llene la base.
// `each`: cuántos admite de una misma conexión al día, para que una sola no gaste los de todos.
const APP = {
  "/api/informe": {what:"informe", bytes:40000, perDay:100, each:5, read:readReport},
  "/api/recuento": {what:"recuento", bytes:3000, perDay:5000, each:20, read:readWeekly}
};
const TABLES = [
  "CREATE TABLE IF NOT EXISTS informes (codigo TEXT PRIMARY KEY, dia TEXT, texto TEXT)",
  "CREATE TABLE IF NOT EXISTS recuentos (dia TEXT, datos TEXT)",
  "CREATE INDEX IF NOT EXISTS recuentos_dia ON recuentos (dia)",
  "CREATE TABLE IF NOT EXISTS red_dias (dia TEXT, que TEXT, total INTEGER, PRIMARY KEY(dia,que))"
];
const madridDay = (ago=0) =>
  new Intl.DateTimeFormat("sv-SE",{timeZone:"Europe/Madrid"}).format(new Date(Date.now()-ago*86400000));

function readReport(data) {
  const text = data.texto;
  return Object.keys(data).length === 1 && typeof text === "string" &&
    text.includes("INFORME DE FLEKO PARA SOPORTE") ? text : null;
}
// Solo pasa un recuento con estos campos y estos valores. Un campo de más, y no se guarda nada.
function readWeekly(data) {
  const {version,tareas,errores,...rest} = data;
  const plain = (o) => o && typeof o === "object" && !Array.isArray(o);
  const counts = (o,key,max) => plain(o) && Object.keys(o).length <= max &&
    Object.entries(o).every(([k,v]) => key(k) && COUNTS.includes(v));
  const good = typeof version === "string" && /^\d{1,3}(\.\d{1,3}){2}(-[a-z0-9.]{1,20})?$/.test(version) &&
    Object.keys(rest).every((k) => Object.hasOwn(ONE_OF,k)) &&
    Object.entries(ONE_OF).every(([k,values]) => values.includes(rest[k])) &&
    counts(tareas,(k) => TASKS.includes(k),TASKS.length) &&
    counts(errores,(k) => /^[a-z0-9_.]{1,60}$/.test(k),20);
  return good ? JSON.stringify(data) : null;
}
function newCode() {
  const letters = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
  const code = [...crypto.getRandomValues(new Uint8Array(8))].map((n) => letters[n%32]).join("");
  return code.slice(0,4)+"-"+code.slice(4);
}
async function withTables(db,run) {
  try { return await run(); }
  catch (e) {
    if (!String(e).includes("no such table")) throw e;
    await db.batch(TABLES.map((sql) => db.prepare(sql)));
    return await run();
  }
}
// Cuántos ha mandado hoy cada conexión. Solo en la memoria de este servidor, que se vacía sola, y en vez de
// la IP, un resumen con una clave al azar que no sale de aquí. No se escribe en ningún sitio.
let seen = {day:"",salt:"",sent:new Map()};
async function tooMany(req,what,each,day) {
  const ip = req.headers.get("CF-Connecting-IP");
  if (!ip) return false;
  if (seen.day !== day || seen.sent.size > 20000) seen = {day,salt:crypto.randomUUID(),sent:new Map()};
  const now = seen;
  // Una casa con IPv6 tiene muchas direcciones: cuenta el principio, que es el mismo.
  const from = ip.includes(":") ? ip.split("::")[0].split(":").slice(0,4).join(":") : ip;
  const hash = await crypto.subtle.digest("SHA-256",new TextEncoder().encode(now.salt+what+from));
  const key = new Uint8Array(hash).join();
  const sent = (now.sent.get(key) || 0)+1;
  now.sent.set(key,sent);
  return sent > each;
}
async function takeFromApp({what,bytes,perDay,each,read},req,env) {
  const reply = (status,data,more) => new Response(data ? JSON.stringify(data) : null,{status,headers:{
    "Cache-Control":"no-store","X-Content-Type-Options":"nosniff",
    ...(data && {"Content-Type":"application/json"}),...more}});
  if (req.method !== "POST") return reply(405,null,{Allow:"POST"});
  // Fleko no es un navegador: una página de otro sitio no puede escribir aquí con las visitas de nadie.
  if (req.headers.has("Origin") || req.headers.get("Content-Type") !== "application/json") return reply(403);
  const length = Number(req.headers.get("Content-Length"));
  if (!length || length > bytes) return reply(413);
  let content = null;
  try { content = read(JSON.parse(await req.text())); } catch { /* no es lo que manda Fleko */ }
  if (content === null) return reply(400);
  const db = env.FLEKO_X;
  if (!db) return reply(503);
  try {
    const day = madridDay();
    if (await tooMany(req,what,each,day)) return reply(429);
    const room = await withTables(db,() => db.prepare(
      "INSERT INTO red_dias (dia,que,total) VALUES (?1,?2,1) ON CONFLICT(dia,que) DO UPDATE SET total=total+1 WHERE total<?3 RETURNING total"
    ).bind(day,what,perDay).first());
    if (!room) return reply(503);
    if (what === "recuento") {
      await db.prepare("INSERT INTO recuentos (dia,datos) VALUES (?,?)").bind(day,content).run();
      return reply(204);
    }
    const code = newCode();
    await db.prepare("INSERT INTO informes (codigo,dia,texto) VALUES (?,?,?)").bind(code,day,content).run();
    return reply(201,{codigo:code});
  } catch { console.warn("Buzón no disponible"); return reply(503); }
}
// Pages no tiene tareas programadas: borra lo de hace 90 días la primera petición de cada día.
let cleaned = "";
async function clean(db) {
  const today = madridDay();
  if (!db || cleaned === today) return;
  cleaned = today;
  try {
    await withTables(db,() => db.batch(["informes","recuentos"].map((table) =>
      db.prepare(`DELETE FROM ${table} WHERE dia<=?`).bind(madridDay(KEEP_DAYS)))));
  } catch { cleaned = ""; console.warn("Limpieza no disponible"); }
}

export default {
  async fetch(req,env,ctx) {
    const url = new URL(req.url);
    ctx.waitUntil(clean(env.FLEKO_X));
    const box = Object.hasOwn(APP,url.pathname) && APP[url.pathname];
    return box ? takeFromApp(box,req,env) : env.ASSETS.fetch(req);
  }
};
