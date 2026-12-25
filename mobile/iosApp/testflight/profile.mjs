import crypto from 'node:crypto'
import fs from 'node:fs'

const [certificateFile, profileFile] = process.argv.slice(2)
const { KEY_FILE, KEY_ID, ISSUER_ID } = process.env
const app = 'ch.orellbuehler.shelfmark'
const name = 'Shelfmark App Store'

const encode = (value) => Buffer.from(JSON.stringify(value)).toString('base64url')
const now = Math.floor(Date.now() / 1000)
const claims = [
  encode({ alg: 'ES256', kid: KEY_ID, typ: 'JWT' }),
  encode({ iss: ISSUER_ID, iat: now, exp: now + 600, aud: 'appstoreconnect-v1' }),
].join('.')
const signature = crypto
  .sign('sha256', Buffer.from(claims), { key: fs.readFileSync(KEY_FILE), dsaEncoding: 'ieee-p1363' })
  .toString('base64url')

async function apple(method, path, data) {
  const answer = await fetch(`https://api.appstoreconnect.apple.com/v1/${path}`, {
    method,
    headers: { Authorization: `Bearer ${claims}.${signature}`, 'Content-Type': 'application/json' },
    body: data && JSON.stringify({ data }),
  })
  const text = await answer.text()
  if (!answer.ok) throw new Error(`${method} ${path}: ${answer.status}\n${text}`)
  return text ? JSON.parse(text).data : undefined
}

const mine = new crypto.X509Certificate(fs.readFileSync(certificateFile)).raw.toString('base64')
const certificates = await apple('GET', 'certificates?limit=200')
const certificate = certificates.find(({ attributes }) => attributes.certificateContent === mine)
if (!certificate) throw new Error('Apple does not list the distribution certificate, so it was revoked or belongs to another team')

const profiles = await apple('GET', 'profiles?limit=200')
let profile = profiles.find(({ attributes }) => attributes.name === name)
if (profile) {
  const signers = await apple('GET', `profiles/${profile.id}/certificates`)
  if (profile.attributes.profileState !== 'ACTIVE' || !signers.some(({ id }) => id === certificate.id)) {
    await apple('DELETE', `profiles/${profile.id}`)
    profile = undefined
  }
}
if (!profile) {
  const ids = await apple('GET', 'bundleIds?limit=200')
  const bundle = ids.find(({ attributes }) => attributes.identifier === app)
  if (!bundle) throw new Error(`${app} is not registered with Apple`)
  profile = await apple('POST', 'profiles', {
    type: 'profiles',
    attributes: { name, profileType: 'IOS_APP_STORE' },
    relationships: {
      bundleId: { data: { type: 'bundleIds', id: bundle.id } },
      certificates: { data: [{ type: 'certificates', id: certificate.id }] },
    },
  })
}
fs.writeFileSync(profileFile, Buffer.from(profile.attributes.profileContent, 'base64'))
console.log(`${name}, valid until ${profile.attributes.expirationDate}`)
