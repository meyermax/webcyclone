export default {
  commandHandler: {
    run() {
      console.info(
        "secret", typeof globalThis.secret,
        "leak", typeof [].leak,
        "polluted", typeof ({}).polluted,
      );
    },
  },
};
