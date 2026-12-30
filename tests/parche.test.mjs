// La firma de los parches (scripts/firmar-parche.mjs): lo que sale es lo que espera Rust.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createPrivateKey } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { patch } from '../scripts/firmar-parche.mjs';

/** La semilla de las pruebas de `update.rs`: 32 sietes. No es la clave de verdad. */
const key = createPrivateKey({ key: Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), Buffer.alloc(32, 7)]), format: 'der', type: 'pkcs8' });

test('el guion firma lo mismo que comprueba Rust', () => {
  const signed = JSON.parse(readFileSync(new URL('parche-firmado.json', import.meta.url), 'utf8'));
  assert.deepEqual(patch('9.9.9', Buffer.from('parche de prueba\n'), key), signed);
});
