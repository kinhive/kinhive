import { vi } from "vitest";

export function mockJsonResponse(payload: unknown) {
	const fetchMock = vi.fn().mockResolvedValue({
		ok: true,
		json: async () => payload,
		text: async () => JSON.stringify(payload) ?? "",
	});
	vi.stubGlobal("fetch", fetchMock);
	return fetchMock;
}

export function mockErrorResponse(
	statusText = "Bad Request",
	body = "invalid payload",
) {
	const fetchMock = vi.fn().mockResolvedValue({
		ok: false,
		statusText,
		text: async () => body,
	});
	vi.stubGlobal("fetch", fetchMock);
	return fetchMock;
}
