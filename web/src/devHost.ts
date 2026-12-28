/** The development host (dev.html): opens `public/sample/Sample.docx`, or a file chosen in the page. */
import { startDevHost } from '@kition/base/dev-host'

startDevHost({ sample: './sample/Sample.docx' })
