import starlight from '@astrojs/starlight';
import { defineConfig } from 'astro/config';

// OmniCode docs/marketing site — static output, SEO-first.
// Content lives in the repository-root `docs/` directory.
export default defineConfig({
  site: 'https://omnicode.dev',
  output: 'static',
  integrations: [
    starlight({
      title: 'OmniCode',
      description:
        'Local-first agent runtime for software work — fast, secure, Rust-powered.',
      defaultLocale: 'root',
      locales: {
        root: { label: 'English', lang: 'en' },
      },
      social: [
        {
          icon: 'github',
          label: 'GitHub',
          href: 'https://github.com/Hilbras/OmniCode',
        },
      ],
      editLink: {
        baseUrl: 'https://github.com/Hilbras/OmniCode/edit/main/docs/',
      },
      sidebar: [
        {
          label: 'Start here',
          items: [
            { label: 'Overview', link: '/' },
            { label: 'Getting started', slug: 'guides/getting-started' },
            { label: 'Quick start', slug: 'guides/quick-start' },
          ],
        },
        {
          label: 'Guides',
          items: [
            { label: 'Terminal UI', slug: 'guides/tui' },
            { label: 'Web UI', slug: 'guides/web' },
            { label: 'Sessions', slug: 'guides/sessions' },
            { label: 'Providers', slug: 'guides/providers' },
            { label: 'Permissions & sandbox', slug: 'guides/permissions-and-sandbox' },
            { label: 'Tools', slug: 'guides/tools' },
            { label: 'Skills', slug: 'guides/skills' },
            { label: 'MCP', slug: 'guides/mcp' },
            { label: 'Subagents & swarm', slug: 'guides/subagents' },
            { label: 'Tasks & cron', slug: 'guides/tasks-and-cron' },
            { label: 'Memory', slug: 'guides/memory' },
            { label: 'Hooks', slug: 'guides/hooks' },
            { label: 'Plugins', slug: 'guides/plugins' },
            { label: 'Compaction', slug: 'guides/compaction' },
            { label: 'Prompt & context', slug: 'guides/prompt-and-context' },
            { label: 'Goals & plan mode', slug: 'guides/goals-and-plan-mode' },
            { label: 'SDK', slug: 'guides/sdk' },
          ],
        },
        {
          label: 'Reference',
          items: [
            { label: 'CLI', slug: 'reference/cli' },
            { label: 'Slash commands', slug: 'reference/slash-commands' },
            { label: 'Configuration', slug: 'reference/configuration' },
            { label: 'Environment variables', slug: 'reference/environment' },
            { label: 'Events', slug: 'reference/events' },
            { label: 'Data & storage', slug: 'reference/storage' },
          ],
        },
        {
          label: 'Architecture',
          items: [
            { label: 'Overview', slug: 'architecture/overview' },
            { label: 'Agent loop', slug: 'architecture/agent-loop' },
            { label: 'Security model', slug: 'architecture/security' },
          ],
        },
        {
          label: 'Project',
          items: [
            { label: 'Roadmap', slug: 'project/roadmap' },
            { label: 'Contributing', slug: 'project/contributing' },
            { label: 'Verification', slug: 'project/verification' },
            { label: 'Changelog', slug: 'project/changelog' },
          ],
        },
      ],
    }),
  ],
});
