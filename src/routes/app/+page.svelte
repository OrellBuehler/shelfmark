<script lang="ts">
	import KeyRound from "@lucide/svelte/icons/key-round";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import AppIcon from "#lib/components/library/AppIcon.svelte";
	import { Button } from "#lib/components/ui/button";
	import { errorMessage } from "#lib/format";
	import { passkeysWork } from "#lib/passkeys";
	import { passkeyForApp } from "#lib/platform/web";

	const request = new URLSearchParams(location.search).get("request") ?? "";

	let busy = $state(false);
	let error = $state("");
	let back = $state("");

	async function signIn() {
		busy = true;
		error = "";
		try {
			const code = await passkeyForApp(request);
			if (!code) return;
			back = `shelfmark://signed-in?code=${code}`;
			location.href = back;
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head><title>Sign in · Shelfmark</title></svelte:head>

<div class="flex size-full items-center justify-center overflow-auto bg-background p-6">
	<div class="flex w-full max-w-xs flex-col items-center gap-8 py-8 text-center">
		<div class="flex flex-col items-center gap-4">
			<AppIcon class="size-20 drop-shadow-md" />
			<div>
				<h1 class="text-2xl font-semibold tracking-tight">Shelfmark</h1>
				<p class="mt-1 text-sm text-muted-foreground">
					{#if !passkeysWork}
						Passkeys need HTTPS and a domain name. Go back to the app and use your password.
					{:else if back}
						You are signed in.
					{:else}
						This signs in the Shelfmark app on this phone. Only go on if you came here from the app.
					{/if}
				</p>
			</div>
		</div>
		{#if passkeysWork}
			<div class="grid w-full gap-3">
				{#if back}
					<Button href={back}>Back to the app</Button>
				{:else}
					<Button disabled={busy} onclick={signIn}>
						{#if busy}<LoaderCircle class="animate-spin" />{:else}<KeyRound />{/if}
						Continue with a passkey
					</Button>
				{/if}
				{#if error}
					<p class="text-[13px] text-destructive" role="alert">{error}</p>
				{/if}
			</div>
		{/if}
	</div>
</div>
