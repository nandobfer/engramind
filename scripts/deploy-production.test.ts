import assert from 'node:assert/strict'
import test from 'node:test'
import { readConfig, runDeploy } from './deploy-production.ts'

const env = {
  DEPLOY_REMOTE_DIR: '/srv/engramind',
  DEPLOY_PROJECT_NAME: 'engramind',
  DEPLOY_IMAGE_ARCHIVE: 'image.tar.gz',
  DEPLOY_IMAGE_TAG: 'test',
  DEPLOY_IMAGE_SHA256: '0'.repeat(64),
  DEPLOY_HEALTHCHECK_URL: 'http://localhost/health/ready',
}

test('a pré-checagem inclui a rede do Prometheus com a lista anterior do GitHub', () => {
  const config = readConfig({ ...env, DEPLOY_REQUIRED_NETWORKS: 'engramind-network,minio-network' })
  const commands: string[] = []
  assert.throws(() => runDeploy(config, {
    exists: () => true,
    log: () => {},
    exec: (_, args) => {
      commands.push(args[1])
      return { status: 1, stdout: '', stderr: 'rede ausente' }
    },
  }), /Pré-verificações no servidor/)
  assert.equal(commands.length, 1)
  assert.deepEqual(commands[0].match(/docker network inspect '[^']+'/g), [
    "docker network inspect 'engramind-network'",
    "docker network inspect 'minio-network'",
    "docker network inspect 'prometheus-network'",
  ])
})

test('preserva redes personalizadas e verifica a rede do Prometheus uma única vez', () => {
  const config = readConfig({
    ...env, DEPLOY_REQUIRED_NETWORKS: 'app-privada, prometheus-network, backup, prometheus-network',
  })
  assert.deepEqual(config.requiredNetworks, ['app-privada', 'prometheus-network', 'backup'])
  assert.deepEqual(readConfig(env).requiredNetworks, ['engramind-network', 'minio-network', 'prometheus-network'])
})
