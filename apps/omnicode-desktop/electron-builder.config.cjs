'use strict';

const pkg = require('./package.json');

const canary = pkg.version.includes('-canary.');
const channel = canary ? 'canary' : 'latest';
const artifactName = `${canary ? 'OmniCodeCanary' : 'OmniCode'}-\${version}-\${os}-\${arch}.\${ext}`;

const genericPublishUrl = process.env.OMNICODE_DESKTOP_PUBLISH_URL;

const publish = genericPublishUrl
  ? [{ provider: 'generic', url: genericPublishUrl, channel }]
  : [{ provider: 'github', owner: 'Hilbras', repo: 'OmniCode', channel }];

module.exports = {
  appId: 'com.hilbras.omnicode.desktop',
  productName: 'OmniCode',
  copyright: 'Hilbras',
  directories: {
    output: 'dist-app',
    buildResources: 'build',
  },
  npmRebuild: false,
  asar: true,
  compression: 'maximum',
  electronLanguages: ['en-US', 'zh-CN', 'zh-TW'],
  files: ['out/**/*', 'package.json'],
  extraResources: [
    { from: 'desktop-dist', to: 'desktop-dist' },
    { from: 'build/icon.png', to: 'icon.png' },
  ],
  publish,
  mac: {
    category: 'public.app-category.developer-tools',
    target: ['dmg', 'zip'],
    icon: 'build/icon.png',
    artifactName,
  },
  win: {
    target: ['nsis'],
    icon: 'build/icon.png',
    artifactName,
  },
  nsis: {
    oneClick: false,
    allowToChangeInstallationDirectory: true,
    deleteAppDataOnUninstall: false,
  },
  linux: {
    target: ['deb'],
    syncDesktopName: true,
    category: 'Development',
    icon: 'build/icon.png',
    executableName: 'omnicode',
    artifactName,
    maintainer: 'Hilbras',
    description: 'OmniCode AI coding workbench',
  },
};
