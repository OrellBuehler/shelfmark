<script lang="ts">
	let { class: className = "size-16" }: { class?: string } = $props();
</script>

<svg viewBox="0 0 256 256" class={className} aria-hidden="true">
	<rect width="256" height="256" rx="58" fill="#0D5E42"/>
	<path d="M78 38h100a18 18 0 0 1 18 18v154a8 8 0 0 1-13 6.3L128 172l-55 44.3A8 8 0 0 1 60 210V56a18 18 0 0 1 18-18z" fill="#F4FAF6"/>
	<rect x="78" y="82" width="26" height="64" rx="5" fill="#0D5E42"/>
	<rect x="110" y="62" width="26" height="84" rx="5" fill="#FF8A4C"/>
	<rect x="150" y="78" width="25" height="68" rx="5" fill="#0D5E42" transform="rotate(-11 150 146)"/>
</svg>
