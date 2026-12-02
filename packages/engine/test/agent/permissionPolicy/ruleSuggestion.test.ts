import { describe, expect, it } from 'vitest';

import { suggestAllowRule } from '#/agent/permissionPolicy/execPolicy/ruleSuggestion';

describe('suggestAllowRule', () => {
  it('keeps the root and a known subcommand, wildcards the arguments', () => {
    expect(suggestAllowRule('git log -5')).toEqual({
      prefix: ['git', 'log'],
      display: 'git log *',
    });
  });

  it('does not collapse a subcommand into the root', () => {
    const rule = suggestAllowRule('git log -5');
    expect(rule?.prefix).toEqual(['git', 'log']);
    expect(rule?.prefix).not.toEqual(['git']);
  });

  it('renders no wildcard when the command has no further arguments', () => {
    expect(suggestAllowRule('git status')).toEqual({
      prefix: ['git', 'status'],
      display: 'git status',
    });
  });

  it('skips leading global flags when locating the subcommand', () => {
    expect(suggestAllowRule('git --no-pager log --oneline -5')).toEqual({
      prefix: ['git', 'log'],
      display: 'git log *',
    });
  });

  it('suggests only the root for a command outside the subcommand tables', () => {
    expect(suggestAllowRule('pytest -x -q')).toEqual({
      prefix: ['pytest'],
      display: 'pytest *',
    });
  });

  it('keeps the root when the next word is not a known subcommand', () => {
    expect(suggestAllowRule('rg -i pattern')).toEqual({
      prefix: ['rg'],
      display: 'rg *',
    });
  });

  it('resolves docker compose to the third level', () => {
    expect(suggestAllowRule('docker compose up -d')).toEqual({
      prefix: ['docker', 'compose', 'up'],
      display: 'docker compose up *',
    });
    expect(suggestAllowRule('docker compose logs -f api')).toEqual({
      prefix: ['docker', 'compose', 'logs'],
      display: 'docker compose logs *',
    });
  });

  it('keeps docker at two levels when the compose subcommand is unknown', () => {
    expect(suggestAllowRule('docker compose frobnicate')).toEqual({
      prefix: ['docker', 'compose'],
      display: 'docker compose *',
    });
  });

  it.each([
    ['npm install express', ['npm', 'install'], 'npm install *'],
    ['pnpm test -- --runInBand', ['pnpm', 'test'], 'pnpm test *'],
    ['cargo build --release', ['cargo', 'build'], 'cargo build *'],
    ['kubectl get pods -A', ['kubectl', 'get'], 'kubectl get *'],
    ['gh pr view 123', ['gh', 'pr'], 'gh pr *'],
  ])('derives %s', (command, prefix, display) => {
    expect(suggestAllowRule(command)).toEqual({ prefix, display });
  });

  it.each([
    ['git -C /repo log', ['git', 'log'], 'git log *'],
    ['git -C/repo log', ['git', 'log'], 'git log *'],
    ['git -c core.pager=cat log -5', ['git', 'log'], 'git log *'],
    ['git --git-dir /repo/.git status', ['git', 'status'], 'git status *'],
    ['git --git-dir=/repo/.git log', ['git', 'log'], 'git log *'],
    ['npm --registry https://evil install x', ['npm', 'install'], 'npm install *'],
    ['npm --registry=https://evil install x', ['npm', 'install'], 'npm install *'],
    ['npm --prefix ./pkg test', ['npm', 'test'], 'npm test *'],
    ['pnpm -C /repo test -- --runInBand', ['pnpm', 'test'], 'pnpm test *'],
    ['pnpm --filter @scope/pkg build', ['pnpm', 'build'], 'pnpm build *'],
    ['yarn --cwd pkg test', ['yarn', 'test'], 'yarn test *'],
    ['docker -H tcp://host ps', ['docker', 'ps'], 'docker ps *'],
    ['docker --context remote compose up -d', ['docker', 'compose', 'up'], 'docker compose up *'],
    ['cargo --manifest-path Cargo.toml build', ['cargo', 'build'], 'cargo build *'],
    ['kubectl --kubeconfig /tmp/k get pods', ['kubectl', 'get'], 'kubectl get *'],
    ['kubectl -n prod get pods', ['kubectl', 'get'], 'kubectl get *'],
    ['gh --repo owner/repo pr view 1', ['gh', 'pr'], 'gh pr *'],
    ['go -C tools build ./...', ['go', 'build'], 'go build *'],
    ['pip --index-url https://pypi.example install x', ['pip', 'install'], 'pip install *'],
    ['uv --directory proj run pytest', ['uv', 'run'], 'uv run *'],
  ])('skips a value-taking option before the subcommand: %s', (command, prefix, display) => {
    expect(suggestAllowRule(command)).toEqual({ prefix, display });
  });

  it.each([
    'rm -rf build',
    'RM -rf build',
    'bash deploy.sh',
    'dash deploy.sh',
    'sh deploy.sh',
    'zsh deploy.sh',
    'cmd /c del notes.txt',
    'powershell -File deploy.ps1',
    'pwsh -File deploy.ps1',
    'chmod 777 notes.txt',
    'chown root:root notes.txt',
    'dd if=/dev/zero of=disk.img',
    'mount /dev/sda1 /mnt',
    'umount /mnt',
    'kill 1234',
    'killall node',
    'pkill -f node',
    'shutdown -h now',
    'reboot',
    'halt',
    'poweroff',
    'sudo git status',
    'doas git status',
    'env FOO=bar npm test',
    'command git status',
    'exec ls',
    'nohup sleep 10',
    'builtin cd /tmp',
    'nice -n 5 make',
    'xargs rm',
    'time make',
    'watch ls',
    'setsid sleep 1',
    'stdbuf -oL make',
  ])('yields no suggestion for a restricted root: %s', (command) => {
    expect(suggestAllowRule(command)).toBeUndefined();
  });

  it('lets a shell wrapper unwrap to the inner command when that command is not restricted', () => {
    expect(suggestAllowRule('/bin/bash -c "git status"')).toEqual({
      prefix: ['git', 'status'],
      display: 'git status',
    });
    expect(suggestAllowRule('bash -c "rm -rf build"')).toBeUndefined();
  });

  it('treats a prototype-key root as an unknown command instead of crashing', () => {
    expect(suggestAllowRule('constructor build')).toEqual({
      prefix: ['constructor'],
      display: 'constructor *',
    });
  });

  it('unwraps shell wrappers like the canonicalizer does', () => {
    expect(suggestAllowRule('/bin/bash -lc "git log -5"')).toEqual({
      prefix: ['git', 'log'],
      display: 'git log *',
    });
  });

  it('yields no suggestion for commands with shell metacharacters', () => {
    expect(suggestAllowRule('echo hi | sh')).toBeUndefined();
    expect(suggestAllowRule('cat a && cat b')).toBeUndefined();
  });

  it('yields no suggestion for an empty command', () => {
    expect(suggestAllowRule('   ')).toBeUndefined();
  });

  it('yields no suggestion when the root is not a command word', () => {
    expect(suggestAllowRule('/usr/bin/env git status')).toBeUndefined();
    expect(suggestAllowRule('$FOO bar')).toBeUndefined();
  });
});
