// Genera el mismo dataset tipo API en JSON y en TOON (mismos objetos)
import { encode, decode } from '@toon-format/toon';
import fs from 'fs';
const N = +(process.argv[2] || 200000);
let s = 0x9E3779B9 >>> 0;
const rnd = (n) => { s ^= s << 13; s >>>= 0; s ^= s >>> 17; s ^= s << 5; s >>>= 0; return s % n; };
const plans = ['free', 'pro', 'team'];
const items = [];
for (let i = 1; i <= N; i++) {
  const u = rnd(50000);
  items.push({ id: i, user_name: 'user_' + u, user_email: 'user_' + u + '@example.com', plan: plans[rnd(3)],
    created_at: '2026-' + String(1 + rnd(12)).padStart(2, '0') + '-' + String(1 + rnd(28)).padStart(2, '0') + 'T' + String(rnd(24)).padStart(2, '0') + ':' + String(rnd(60)).padStart(2, '0') + ':00Z',
    score: rnd(100000) / 1000, active: rnd(2) === 0, source: 'api', version: 3 });
}
const doc = { items };
const json = JSON.stringify(doc);
const jsonPretty = JSON.stringify(doc, null, 2);
const toon = encode(doc);
fs.writeFileSync('../../data/api.json', json);
fs.writeFileSync('../../data/api.pretty.json', jsonPretty);
fs.writeFileSync('../../data/api.toon', toon);
fs.writeFileSync('../../data/api.jsonl', items.map(o => JSON.stringify(o)).join('\n') + '\n');
// verificacion: TOON decodifica a lo mismo
const back = decode(toon);
const ok = JSON.stringify(back) === json;
console.log(JSON.stringify({ N, json: json.length, json_pretty: jsonPretty.length, toon: toon.length, toon_roundtrip_equal: ok }));
console.log(toon.slice(0, 400));
