// `items` gets the `context` that `pickLists.show` passed: the same list for the cats and the dogs.
import { notifications, pickLists, type PickItem, type Plugin } from "webcyclone:plugin";

const pets: Record<string, { name: string; old: boolean }[]> = {
  cats: [{ name: "Tom", old: true }, { name: "Kit", old: false }],
  dogs: [{ name: "Rex", old: true }, { name: "Bo", old: false }],
};

function item(name: string, group: string | undefined, pinned: boolean): PickItem {
  return {
    label: { tag: "data", val: name },
    groupKey: group,
    pinned,
    command: { command: "author.pets.chosen", arguments: [{ name: "pet", value: { tag: "text", val: name } }] },
  };
}

export default {
  pickListHandler: {
    items(list, context) {
      const found = pets[context ?? "cats"] ?? [];
      const any: PickItem = {
        label: { tag: "message", val: { key: "lists.any", arguments: [] } },
        pinned: true,
        command: { command: "author.pets.chosen", arguments: [{ name: "pet", value: { tag: "text", val: found[0]?.name ?? "" } }] },
      };
      return [any, ...found.map((pet) => item(pet.name, pet.old ? "lists.old" : "lists.young", false))];
    },
  },
  commandHandler: {
    run(command, args) {
      if (command === "author.pets.cats") {
        pickLists.show("author.pets.list", "cats", { tag: "center" });
      } else if (command === "author.pets.dogs") {
        pickLists.show("author.pets.list", "dogs", { tag: "center" });
      } else if (command === "author.pets.chosen") {
        const pet = args.find((arg) => arg.name === "pet")?.value;
        notifications.show("author.pets.said", [{ name: "pet", value: pet?.tag === "text" ? pet.val : "" }]);
      }
    },
  },
} satisfies Plugin;
