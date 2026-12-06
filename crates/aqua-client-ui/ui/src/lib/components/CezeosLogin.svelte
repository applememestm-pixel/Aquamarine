<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  let requestText = $state("");
  let proof = $state("");
  let error = $state("");
  let busy = $state(false);

  async function approve(event: SubmitEvent) {
    event.preventDefault();
    proof = "";
    error = "";
    busy = true;
    try {
      const request = JSON.parse(requestText);
      const { challenge, issuer, audience, purpose } = request ?? {};
      if (typeof challenge !== "string" || !/^[\w-]{43}$/.test(challenge) ||
          issuer !== "https://geo.aquamarinemessenger.pw" || audience !== "https://cezeos.pw" || purpose !== "link") {
        throw new Error("Скопируйте запрос входа с cezeos.pw целиком.");
      }
      ({ proof } = await invoke<{ proof: string }>("cezeos_login_proof", { request }));
    } catch (cause) {
      error = String(cause);
    } finally {
      busy = false;
    }
  }
</script>

<section>
  <h3>CeZeOs ID</h3>
  <p>Подтвердите вход в CeZeOs с текущим аккаунтом Aquamarine.</p>
  <form onsubmit={approve}>
    <label>Запрос входа с cezeos.pw
      <textarea bind:value={requestText} maxlength="2048" required disabled={busy}></textarea>
    </label>
    <button type="submit" disabled={busy}>Подтвердить вход</button>
    {#if error}<p role="alert">{error}</p>{/if}
    {#if proof}
      <label>Скопируйте подтверждение обратно в CeZeOs
        <textarea value={proof} readonly></textarea>
      </label>
    {/if}
  </form>
</section>
