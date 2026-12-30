import { createHash } from 'node:crypto';
import { readFile, readdir, stat, writeFile } from 'node:fs/promises';
import { setVersion } from './version.mjs';

export const packages = [
  ['macos-arm64.dmg', 'macOS — Apple Silicon (M1 / M2 / M3 / M4, с 2020 года) (.dmg)'],
  ['macos-x64.dmg', 'macOS — Intel (старые Mac до 2020 года) (.dmg)'],
  ['windows-x64-setup.exe', 'Windows 10 / 11 (64-bit, установщик .exe)'],
  ['windows-x64.zip', 'Windows 10 / 11 (64-bit, портативный архив .zip)'],
  ['linux-x64.deb', 'Linux — Ubuntu / Debian / Mint (x64, .deb)'],
  ['linux-x64.tar.gz', 'Linux — универсальный архив (x64, .tar.gz)'],
  ['linux-arm64.tar.gz', 'Linux — универсальный архив (ARM64, .tar.gz)'],
];
const filenames = version => packages.map(([suffix]) => `Koe-${version}-${suffix}`);

export async function verifyRelease(_, { nextRelease: { version } }) {
  if (version !== process.env.RELEASE_VERSION) throw Error('Release version changed since build');
  const files = await readdir('release');
  const expected = filenames(version);
  if (files.length !== expected.length || expected.some(name => !files.includes(name))) {
    throw Error('Incomplete or unexpected assets. Expected ' + expected.join(', '));
  }
  for (const name of expected) {
    const info = await stat('release/' + name);
    if (!info.isFile() || info.size <= 1024 * 1024) throw Error('Invalid asset ' + name);
  }
}

export async function prepare(_, { nextRelease: { version } }) {
  setVersion(version);
  const sums = [];
  for (const file of filenames(version).sort()) {
    const hash = createHash('sha256').update(await readFile('release/' + file)).digest('hex');
    sums.push(hash + '  ' + file);
  }
  await writeFile('release/SHA256SUMS.txt', sums.join('\n') + '\n');
}

export function generateNotes(_, { nextRelease: { version } }) {
  const link = file => `[${file}](https://github.com/d0kur0/koe/releases/download/v${version}/${file})`;
  return [
    '### Что скачать', '',
    '| Система | Какой файл выбрать |', '| :--- | :--- |',
    ...filenames(version).map((file, i) => `| ${packages[i][1]} | ${link(file)} |`), '',
    '**Как узнать, какой у вас Mac** — откройте  → «Об этом Mac». Для чипа Apple выберите arm64, для процессора Intel — x64.',
    '', 'Перед установкой сверьте SHA-256 файла с ' + link('SHA256SUMS.txt') + '.',
    '', '### Первый запуск на macOS', '',
    'Откройте DMG и перетащите Koe.app в «Программы». Приложение подписано ad-hoc без notarization. Если macOS блокирует проверенную копию, снимите карантин в Терминале.',
    '', '```sh', 'xattr -dr com.apple.quarantine /Applications/Koe.app', '```', '',
    'Если прав недостаточно, повторите команду с sudo. При вводе пароля символы не отображаются.',
    '', '```sh', 'sudo xattr -dr com.apple.quarantine /Applications/Koe.app', '```', '',
    'В системных настройках разрешите Koe доступ к микрофону («Микрофон») и «Универсальный доступ» (Accessibility).',
    '', '### Первый запуск на Windows', '',
    'Установщик добавляет koe-ctl в PATH пользователя. Откройте новый терминал. У Koe нет сертификата издателя. Для проверенного файла в SmartScreen выберите «Подробнее» → «Выполнить в любом случае».',
    '', '### Запуск на Linux', '',
    'Установите .deb через sudo apt install ./Koe-' + version + '-linux-x64.deb или распакуйте .tar.gz и запустите ./koe. Нужны AppIndicator и libxkbcommon-x11-0. В Wayland привяжите `koe-ctl trigger toggle` к системному сочетанию клавиш.',
  ].join('\n');
}
