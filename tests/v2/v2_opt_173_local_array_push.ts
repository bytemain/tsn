export {};

// An individual array can inherit push from a different prototype.
const values: number[] = [];
(values as any).__proto__ = {
    push(this: any, x: number) {
        this[0] = x + 1;
        return 42;
    }
};
console.log(values.push(3), values[0]);
