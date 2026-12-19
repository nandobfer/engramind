import assert from 'node:assert/strict'
import { test } from 'node:test'
import { readConfig, runDeploy } from './deploy-production.ts'

test('limita a conexão de SSH e SCP e não repete uma transferência já iniciada', () => {
  const config = readConfig({
    DEPLOY_HOST: 'deploy.example.com', DEPLOY_SSH_PORT: '2200', DEPLOY_SSH_USER: 'deploy',
    DEPLOY_SSH_KEY: '/tmp/key', DEPLOY_KNOWN_HOSTS: '/tmp/known_hosts',
    DEPLOY_IMAGE_ARCHIVE: 'image.tar.gz', DEPLOY_IMAGE_TAG: 'a'.repeat(40),
    DEPLOY_IMAGE_SHA256: 'b'.repeat(64), DEPLOY_PROJECT_NAME: 'engramind',
    DEPLOY_REMOTE_DIR: '/srv/engramind', DEPLOY_HEALTHCHECK_URL: 'http://localhost/health/ready',
  })
  const calls = []
  assert.throws(() => runDeploy(config, {
    exists: () => true, log: () => {},
    exec(file, args) {
      calls.push(file)
      assert.equal(args[args.indexOf(file === 'ssh' ? '-p' : '-P') + 1], '2200')
      for (const option of ['ConnectTimeout=15', 'ConnectionAttempts=3', 'StrictHostKeyChecking=yes', 'BatchMode=yes']) {
        assert.equal(args[args.indexOf(option) - 1], '-o')
      }
      return file === 'scp'
        ? { status: 1, stdout: '', stderr: 'transferência interrompida' }
        : { status: 0, stdout: config.expectedArchitecture, stderr: '' }
    },
  }), /transferência interrompida/)
  assert.ok(calls.includes('ssh'))
  assert.equal(calls.filter(file => file === 'scp').length, 1)
})
