// Firma un instalador de Fleko para que las copias de la web se actualicen solas. Lo que escribe es el
// version.json de fleko.dev, y lo comprueba src/update.rs.
//   node scripts/firmar-parche.mjs --crear --clave <archivo.pem>      crea la clave (nunca pisa otra)
//   node scripts/firmar-parche.mjs <Fleko_X.Y.Z_x64-setup.exe> --clave <archivo.pem> --salida <version.json>
// La clave privada de Fleko no está aquí ni en ningún repositorio: sin ella nadie más puede firmar un parche.
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/** La clave pública en hexadecimal, como va en `update.rs`. */
export const publicHex = (key) => createPublicKey(key).export({ type: 'spki', format: 'der' }).subarray(-32).toString('hex');

/** Lo que va en version.json. El texto firmado es el mismo que arma `Patch::message`. */
export function patch(version, bytes, key) {
  const size = bytes.length;
  const sha256 = createHash('sha256').update(bytes).digest('hex');
  const signature = sign(null, Buffer.from(`fleko-parche\n${version}\n${size}\n${sha256}\n`), key).toString('hex');
  return { version, size, sha256, signature };
}

function main(args) {
  const opt = (name) => {
    const value = args.includes(name) && args[args.indexOf(name) + 1];
    if (!value) throw new Error(`Falta ${name} <archivo>`);
    return value;
  };
  const keyFile = opt('--clave');
  if (args[0] === '--crear') {
    const { privateKey } = generateKeyPairSync('ed25519');
    writeFileSync(keyFile, privateKey.export({ type: 'pkcs8', format: 'pem' }), { mode: 0o600, flag: 'wx' });
    console.log(`Clave creada en ${keyFile}\nClave pública: ${publicHex(privateKey)}`);
    return;
  }
  const version = /^Fleko_(\d+\.\d+\.\d+)_x64-setup\.exe$/.exec(path.basename(args[0] ?? ''))?.[1];
  if (!version) throw new Error('Falta el instalador: Fleko_X.Y.Z_x64-setup.exe');
  const out = opt('--salida');
  writeFileSync(out, `${JSON.stringify(patch(version, readFileSync(args[0]), createPrivateKey(readFileSync(keyFile))))}\n`);
  console.log(`Fleko ${version} firmado en ${out}`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
