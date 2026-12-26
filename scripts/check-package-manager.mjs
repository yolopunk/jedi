const agent = process.env.npm_config_user_agent ?? ''
if (!agent.startsWith('pnpm/')) {
  console.error('Jedi uses pnpm. Run pnpm install --frozen-lockfile.')
  process.exitCode = 1
}
