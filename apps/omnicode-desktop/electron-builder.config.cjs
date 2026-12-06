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
  afterPack: async (context) => {
    const path = require('node:path');
    const { flipFuses, FuseVersion, FuseV1Options } = require('@electron/fuses');
    const executableName =
      context.packager.executableName ?? context.packager.appInfo.productFilename;
    const binary = path.join(
      context.appOutDir,
      process.platform === 'win32' ? `${executableName}.exe` : executableName,
    );
    const fuses = {
      version: FuseVersion.V1,
      [FuseV1Options.RunAsNode]: false,
      [FuseV1Options.EnableNodeCliInspectArguments]: false,
      [FuseV1Options.EnableNodeOptionsEnvironmentVariable]: false,
      [FuseV1Options.EnableCookieEncryption]: true,
      [FuseV1Options.OnlyLoadAppFromAsar]: true,
      [FuseV1Options.GrantFileProtocolExtraPrivileges]: false,
    };
    if (process.platform === 'darwin') {
      fuses[FuseV1Options.EnableEmbeddedAsarIntegrityValidation] = true;
    }
    await flipFuses(binary, fuses);
  },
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
