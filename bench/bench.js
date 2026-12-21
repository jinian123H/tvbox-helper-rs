// Benchmark of the original JavaScript core operations (copied from TVBOX助手 v1.9.9 out/main/index.js).
const crypto = require('crypto');

const jarRegex = /(?<=['"]?\s*spider\s*['"]?\s*:\s*['"]\s*(img\+)?)(https?:\/\/|\.\/)([^'"\s]+\/)?([^'"\s;?}]+)/g;
const linkRegex = /(?<!['"]\s*spider\s*['"]\s*:\s*['"])(?<=['"]\s*)(https?:\/\/|\.\/)(?:[^'"\s]+\/)?((?!tok)[^'"\s\/]+\.(?:json|js|py|jar|txt|m3u)(\?[^'"\s]+)?)(?=\s*['";])/g;

function sample() {
  let parts = ["spider: 'img+https://cdn.example.test/fty.jar'", 'sites: ['];
  for (let i = 0; i < 200; i++) {
    parts.push(`{api: 'https://cdn.example.test/lib/resource_${i}.js', name: 'site_${i}'},`);
  }
  parts.push(']');
  return parts.join('\n');
}

function extract(text) {
  return {
    jar: (text.match(jarRegex) || [])[0] || '',
    links: text.match(linkRegex) || [],
  };
}

function replace(text) {
  return text
    .replace(jarRegex, './fty.jar')
    .replace(linkRegex, (m, p1, p2) => `./lib/${p2}`);
}

function hash(text) {
  return crypto.createHash('sha256').update(text).digest('hex');
}

const text = sample();
const large = text.repeat(80);

let t = process.hrtime.bigint();
for (let i = 0; i < 1000; i++) {
  const e = extract(text);
  if (e.links.length !== 200) throw new Error('unexpected link count');
  replace(text);
}
const extractMs = Number(process.hrtime.bigint() - t) / 1e6;

t = process.hrtime.bigint();
for (let i = 0; i < 200; i++) hash(large);
const hashMs = Number(process.hrtime.bigint() - t) / 1e6;

console.log(JSON.stringify({ extractReplace_1000_ms: +extractMs.toFixed(2), sha256_1MBx200_ms: +hashMs.toFixed(2), bytes: large.length }, null, 2));
