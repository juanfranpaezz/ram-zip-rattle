// Valida el codificador TOON de ctxarena contra la libreria de referencia @toon-format/toon
import { encode, decode } from '../../prototype/toon/node_modules/@toon-format/toon/dist/index.mjs';
import fs from 'fs';
import { isDeepStrictEqual } from 'util';
const lines = fs.readFileSync(process.argv[2], 'utf8').trim().split('\n');
let ok = 0, same = 0, bad = [];
for (const l of lines) {
  const { json, toon } = JSON.parse(l); const obj = JSON.parse(json);
  let dec; try { dec = decode(toon); } catch (e) { bad.push({ err: String(e).slice(0, 120), toon: toon.slice(0, 200), json: json.slice(0, 200) }); continue; }
  if (isDeepStrictEqual(dec, obj)) ok++; else bad.push({ mismatch: true, toon: toon.slice(0, 200), json: json.slice(0, 200) });
  if (encode(obj) === toon) same++;
}
console.log(JSON.stringify({ total: lines.length, roundtrip_ok: ok, byte_identical_to_reference: same, fails: bad.length, examples: bad.slice(0, 4) }));
