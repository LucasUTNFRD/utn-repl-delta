import { build } from 'esbuild';
import { gzipSync } from 'node:zlib';
import { readFile, writeFile } from 'node:fs/promises';

const result = await build({
  absWorkingDir: import.meta.dirname,
  entryPoints: ['editor.js'],
  outfile: 'dist/editor.js',
  bundle: true,
  format: 'esm',
  target: 'es2022',
  legalComments: 'eof',
  minify: true,
  metafile: true,
  write: false,
});

const [editor] = result.outputFiles;
const dependencies = new Set();
for (const input of Object.keys(result.metafile.inputs)) {
  const entry = /^node_modules\/((?:@[^/]+\/)?[^/]+)\//.exec(input);
  if (entry) dependencies.add(entry[1]);
}
const licenses = await Promise.all([...dependencies].sort().map(async name => {
  const license = await readFile(new URL(`./node_modules/${name}/LICENSE`, import.meta.url), 'utf8');
  return `${name}\n${license.trim()}`;
}));
const notices = licenses.join('\n\n').replaceAll('*/', '* /');
const bundle = Buffer.concat([editor.contents, Buffer.from(`/*!\n${notices}\n*/\n`)]);
const workspace = await readFile(new URL('./workspace.js', import.meta.url));
const compressedEditor = gzipSync(bundle, { level: 9 }).length;
const compressedWorkspace = gzipSync(workspace, { level: 9 }).length;
const compressedTotal = compressedEditor + compressedWorkspace;
if (compressedTotal > 250 * 1024) {
  throw new Error(`Editor JavaScript exceeds 250 KiB gzip (${compressedTotal} bytes)`);
}
await writeFile(editor.path, bundle);
console.log(`Editor JavaScript: ${bundle.length + workspace.length} bytes raw, ${compressedTotal} bytes gzip across both scripts`);
