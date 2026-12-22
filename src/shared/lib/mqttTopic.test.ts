import { describe, expect, it } from "vitest";
import { generateMqttTopic } from "./mqttTopic";

describe("generateMqttTopic", () => {
  it("creates a 128-bit random topic under the tiez prefix", () => {
    const first = generateMqttTopic();
    const second = generateMqttTopic();

    expect(first.startsWith("tiez/tiez_")).toBe(true);
    const suffix = first.slice("tiez/tiez_".length);
    expect(suffix).toMatch(/^[0-9a-f]{32}$/);
    expect(second).not.toBe(first);
  });
});
