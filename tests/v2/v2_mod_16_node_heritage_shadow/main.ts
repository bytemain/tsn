import * as events from "node:events";
import * as catalog from "./base.ts";

// An import without this member must not hide a local constructor.
const factory = {
  build() {
    var events = { Local: class { value() { return "local"; } } };
    class Derived extends events.Local {}
    return new Derived().value();
  },
};

// An import that also exports Base must not silently win either.
function read(catalog: { Base: new () => { value(): string } }) {
  class Derived extends catalog.Base {}
  return new Derived().value();
}

function nested() {
  const events = { group: { Base: class { value() { return "nested"; } } } };
  return class extends events.group.Base {};
}

console.log(factory.build(), read({ Base: class { value() { return "parameter"; } } }), new (nested())().value());

// Outside the shadowing scopes these still refer to the real imports.
class Imported extends catalog.Base {}
class Bus extends events.EventEmitter {}
console.log(new Imported().value(), new Bus() instanceof events.EventEmitter);
