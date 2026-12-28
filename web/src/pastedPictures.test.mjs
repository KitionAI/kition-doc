// What a paste of HTML leaves out (pastedPictures.ts).
import test from 'node:test'
import assert from 'node:assert/strict'
import { leavesPictures } from './pastedPictures.ts'

test('a picture named by an address is left out, one carried in the HTML is not', () => {
  assert.equal(leavesPictures('<p>words</p>'), false)
  assert.equal(leavesPictures('<p><img width="120" src="data:image/png;base64,AAAA"></p>'), false)
  assert.equal(leavesPictures('<p><img width="120"  height="80"  src="file:////tmp/office/image1.jpg" ></p>'), true)
  assert.equal(leavesPictures('<img src=https://example.com/a.png>'), true)
  // The browser took the address away.
  assert.equal(leavesPictures('<img width="120" alt="chart">'), true)
  assert.equal(leavesPictures('<img src="data:image/png;base64,AAAA"><img src="file:///a.png">'), true)
})
