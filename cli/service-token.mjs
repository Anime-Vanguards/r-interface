// The service token (native/src/serve/token.rs): what keeps other programs and user accounts on this machine from
// driving r-interface's local services, whose jobs read and write files as the account that started them.
//
// A request carries `X-R-Interface-Token: <proof>`, the hex HMAC-SHA256 of "<port>/<nonce>" keyed with the token file's text,
// where the nonce is the service's own (it names it in the 403 that refuses a request without a good proof). The token itself is never sent, and a proof is good for that one service only.
//
//   proof(token, port, nonce)   the X-R-Interface-Token value
//   readToken(dir)              the token in <dir>/service.token, or null

import fs from "node:fs";
import path from "node:path";
import { createHmac } from "node:crypto";

export const HEADER = "x-r-interface-token";
export const FILE = "service.token";

export function proof(token, port, nonce) {
	return createHmac("sha256", token).update(`${port}/${nonce}`).digest("hex");
}

export function readToken(dir) {
	try {
		const token = fs.readFileSync(path.join(dir, FILE), "utf8").trim();
		return /^[0-9a-f]{64}$/i.test(token) ? token.toLowerCase() : null;
	} catch {
		return null;
	}
}
