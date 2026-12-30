export {};

// Different slot orders, one indexed receiver, and an early exit before
// three of the reads. The cached layout must never cache a field value.
class Sample {
  weight = 1;
  red = 2;
  green = 3;
  blue = 5;
}
class Other {
  blue = 7;
  green = 11;
  red = 13;
  weight = 17;
}
class Third {
  green = 19;
  weight = 23;
  blue = 29;
  red = 31;
}
function sample() {
  const values = [new Sample(), new Other(), new Sample(), new Third()];
  const sums = [0, 0, 0];
  for (let frame = 0; frame < 5; frame++) {
    for (let j = 0; j < values.length; j++) {
      const row = values[j];
      const intensity = row.weight - frame;
      if (intensity <= 0) continue;
      const r = row.red * intensity;
      const g = row.green * intensity;
      const b = row.blue * intensity;
      sums[0] += r;
      sums[1] += g;
      sums[2] += b;
    }
    console.log(sums[0], sums[1], sums[2]);
    values[0].weight += 2;
    values[1].green += 7;
    values[3].red = -frame;
  }
}
sample();
