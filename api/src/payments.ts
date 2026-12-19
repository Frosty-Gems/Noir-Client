import type { AppConfig } from './config.ts';
import type { OrderRow, ProductRow } from './db.ts';
import { HttpError } from './errors.ts';

export type StripeSession = { id: string; url: string };

/**
 * Create a Stripe Checkout Session through Stripe's REST API.
 * The price always comes from the server-side product row, never from the browser.
 */
export async function createStripeCheckout(
  config: AppConfig,
  input: { order: OrderRow; product: ProductRow; email: string },
): Promise<StripeSession> {
  if (!config.stripeSecretKey) {
    throw new HttpError(
      503,
      'stripe_not_configured',
      'Stripe is not configured. Set STRIPE_SECRET_KEY and STRIPE_WEBHOOK_SECRET on the server.',
    );
  }

  const { order, product, email } = input;
  const params = new URLSearchParams();
  params.set('mode', 'payment');
  params.set('success_url', `${config.publicUrl}/?checkout=success&order=${encodeURIComponent(order.id)}`);
  params.set('cancel_url', `${config.publicUrl}/?checkout=cancel`);
  params.set('client_reference_id', order.id);
  params.set('customer_email', email);
  params.set('line_items[0][quantity]', '1');
  params.set('line_items[0][price_data][currency]', product.currency.toLowerCase());
  params.set('line_items[0][price_data][unit_amount]', String(product.price_cents));
  params.set('line_items[0][price_data][product_data][name]', product.name);
  params.set('line_items[0][price_data][product_data][description]', product.description);
  params.set('metadata[order_id]', order.id);
  params.set('metadata[user_id]', order.user_id);
  params.set('metadata[product_id]', product.id);

  let response: Response;
  try {
    response = await fetch('https://api.stripe.com/v1/checkout/sessions', {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${config.stripeSecretKey}`,
        'Content-Type': 'application/x-www-form-urlencoded',
        'Idempotency-Key': `checkout-${order.id}`,
        'User-Agent': 'NoirClient/0.1',
      },
      body: params,
      signal: AbortSignal.timeout(20_000),
    });
  } catch (error) {
    console.error('Stripe checkout request failed:', error instanceof Error ? error.message : error);
    throw new HttpError(502, 'checkout_failed', 'Could not reach the payment provider. Try again.');
  }

  const text = await response.text();
  let data: { id?: unknown; url?: unknown; error?: { message?: unknown } } = {};
  try {
    data = JSON.parse(text) as typeof data;
  } catch {
    // Handled below with a generic message.
  }

  if (!response.ok || typeof data.id !== 'string' || typeof data.url !== 'string') {
    console.error(
      'Stripe checkout error:',
      response.status,
      typeof data.error?.message === 'string' ? data.error.message : text.slice(0, 200),
    );
    throw new HttpError(502, 'checkout_failed', 'The payment provider could not start checkout. Try again.');
  }

  return { id: data.id, url: data.url };
}
