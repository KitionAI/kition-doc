// How a browser test ends, also when its browser no longer answers.

/** Whether `work` was done within `ms`. An error of it goes to the caller. */
export async function within(ms, work) {
  let timer
  const late = new Promise((resolve) => {
    timer = setTimeout(resolve, ms, false)
  })
  try {
    return await Promise.race([work.then(() => true), late])
  } finally {
    clearTimeout(timer)
  }
}

/**
 * Closes a test's browser or server (`name` says which). One that is not closed within `patience` fails the
 * test, whatever the test ends with, and is left as it is: it ends with the process, as Playwright ends the
 * browsers it launched when its process exits. It would keep the process going, so that is ended once the
 * test has had as long again, and `rest`, for what it still has to close and to write.
 */
export async function close(name, opened, { patience = 20_000, rest = 5_000 } = {}) {
  if (await within(patience, opened.close())) return
  console.log(`FAIL the ${name} did not close in ${patience / 1000} s: it is ended with the test`)
  process.on('exit', () => {
    process.exitCode ||= 1
  })
  setTimeout(() => process.exit(1), patience + rest)
}
