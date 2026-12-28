// What `work` gives, or an error saying `late` once `ms` are over. The clock stops as soon as there is an answer: a timer left
// running keeps the process alive until it ends, long after everything is done.
export async function within(ms, work, late) {
	let clock;
	const limit = new Promise((_, reject) => {
		clock = setTimeout(() => reject(new Error(late)), ms);
	});
	try {
		return await Promise.race([work, limit]);
	} finally {
		clearTimeout(clock);
	}
}
