export const encoder = new TextEncoder();

export function keyBytes(key: string): Array<number> {
    return Array.from(encoder.encode(key));
}