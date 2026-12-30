import { versionFiles } from './scripts/version.mjs';
import { packages } from './scripts/release-plugin.mjs';

export const analysisPlugins = [
  ['@semantic-release/commit-analyzer', { preset: 'conventionalcommits' }],
  ['@semantic-release/release-notes-generator', { preset: 'conventionalcommits' }],
];

export default {
  branches: ['main'],
  repositoryUrl: 'https://github.com/d0kur0/koe.git',
  tagFormat: 'v${version}',
  plugins: [
    ...analysisPlugins,
    './scripts/release-plugin.mjs',
    ['@semantic-release/changelog', { changelogFile: 'CHANGELOG.md' }],
    ['@semantic-release/git', {
      assets: ['CHANGELOG.md', ...versionFiles],
      message: 'chore(release): ${nextRelease.version} [skip ci]\n\n${nextRelease.notes}',
    }],
    ['@semantic-release/github', {
      assets: [
        ...packages.map(([suffix, label]) => ({ path: 'release/Koe-*-' + suffix, label })),
        { path: 'release/SHA256SUMS.txt', label: 'SHA-256 контрольные суммы (SHA256SUMS.txt)' },
      ],
      successComment: false, failComment: false, failTitle: false, releasedLabels: false,
    }],
  ],
};
