export const MARKETPLACES = [
	{ key: "us", name: "United States", domain: "audible.com" },
	{ key: "uk", name: "United Kingdom", domain: "audible.co.uk" },
	{ key: "germany", name: "Germany", domain: "audible.de" },
	{ key: "france", name: "France", domain: "audible.fr" },
	{ key: "canada", name: "Canada", domain: "audible.ca" },
	{ key: "australia", name: "Australia", domain: "audible.com.au" },
	{ key: "italy", name: "Italy", domain: "audible.it" },
	{ key: "spain", name: "Spain", domain: "audible.es" },
	{ key: "india", name: "India", domain: "audible.in" },
	{ key: "japan", name: "Japan", domain: "audible.co.jp" },
	{ key: "brazil", name: "Brazil", domain: "audible.com.br" }
];

export const marketplaceName = (key: string) => MARKETPLACES.find((m) => m.key === key)?.name ?? key;

export function marketplaceLabel(key: string) {
	const m = MARKETPLACES.find((x) => x.key === key);
	return m ? `${m.name} (${m.domain})` : key;
}
