import * as z from "zod";
import { schemas } from "../src/client/generated/openapi.zod.mts";

// A mocked route must answer with a payload the generated client would accept
// from a live backend; otherwise the drift surfaces as a UI timeout instead of
// a fixture error. The wrappers mirror the response schemas in
// `src/client/api-rest.mts`.
const MOCK_SCHEMAS = {
	mounts: z.array(schemas.MountInfoResponse),
	nodeInfo: schemas.NodeInfoResponse,
	sharesList: z.array(schemas.Share),
	sharePeers: z.array(schemas.SharePeerResponse),
	shareConflicts: z.array(schemas.SyncConflictRecord),
	shareSyncProgress: schemas.ShareSyncProgressResponse,
	shareSelection: schemas.ShareSelectionResponse,
	"tickets/issued": z.array(schemas.IssuedTicketRecord),
	"tickets/joined": z.array(schemas.JoinedTicketRecord),
	activity: z.array(schemas.ActivityEvent),
	peers: z.array(schemas.PeerSessionResponse),
} satisfies Record<string, z.ZodType>;

export type MockedEndpoint = keyof typeof MOCK_SCHEMAS;

type MockedPayload<E extends MockedEndpoint> = z.input<
	(typeof MOCK_SCHEMAS)[E]
>;

/**
 * Prove a route fixture matches the generated schema, then hand it back
 * unchanged for `route.fulfill({ json })`.
 */
export function mockedPayload<E extends MockedEndpoint>(
	endpoint: E,
	payload: MockedPayload<E>,
): MockedPayload<E> {
	const parsed = MOCK_SCHEMAS[endpoint].safeParse(payload);
	if (!parsed.success) {
		const issues = parsed.error.issues
			.map((issue) => `${issue.path.join(".") || "<root>"}: ${issue.message}`)
			.join("; ");
		throw new Error(
			`mock for /api/${endpoint} does not match the generated schema: ${issues}`,
		);
	}
	return payload;
}
