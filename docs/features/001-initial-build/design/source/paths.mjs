// Where the generator reads and writes. WORK is a temporary folder that can be deleted at any time.
import { tmpdir } from 'node:os'; import { join } from 'node:path'; import { fileURLToPath } from 'node:url';
process.chdir(fileURLToPath(new URL('.', import.meta.url)));
export const EXPORT = '..', ART = '../assets', WORK = join(tmpdir(), 'leview-design');
