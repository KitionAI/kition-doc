/** Whether pasting `html` leaves pictures out: those it names by an address (a file of the other application's, a web page's) without the picture itself. */
export const leavesPictures = (html: string) => (html.match(/<img\b[^>]*>/gi) ?? []).some((tag) => !/\ssrc\s*=\s*["']?\s*data:/i.test(tag))
