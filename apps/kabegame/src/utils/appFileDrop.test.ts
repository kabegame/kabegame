import { describe, expect, it } from "vitest";
import { classifyAppDrop } from "./appFileDrop";
import type { DragFileItem } from "./dragFileZones";

const file = (path: string, kind: Partial<DragFileItem> = {}): DragFileItem => ({
  path,
  isDirectory: false,
  isImage: false,
  isVideo: false,
  isKgpg: false,
  ...kind,
});

const image = file("/a.png", { isImage: true });
const video = file("/b.mp4", { isVideo: true });
const folder = file("/dir", { isDirectory: true });
const kgpg = file("/p.kgpg", { isKgpg: true });
const text = file("/notes.txt");

describe("classifyAppDrop：应用层拖入分类", () => {
  it("全是不支持的文件返回 null", () => {
    expect(classifyAppDrop([text, file("/x.zip")])).toBeNull();
    expect(classifyAppDrop([])).toBeNull();
  });

  it("全是 .kgpg 算插件包，不支持的项先被去掉", () => {
    const other = file("/q.kgpg", { isKgpg: true });
    expect(classifyAppDrop([kgpg, text, other])).toEqual({ kind: "plugins", plugins: [kgpg, other] });
  });

  it("媒体、文件夹与插件包混在一起时算本地资源，插件包记为忽略", () => {
    expect(classifyAppDrop([image, kgpg, folder, video, text])).toEqual({
      kind: "local",
      media: [image, video],
      folders: [folder],
      ignoredPlugins: [kgpg],
    });
  });

  it("只有文件夹也算本地资源", () => {
    expect(classifyAppDrop([folder])).toEqual({ kind: "local", media: [], folders: [folder], ignoredPlugins: [] });
  });
});
