<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { Icon } from '@vendor/app-ui';
import ProviderForm from './ProviderForm.vue';

const emit = defineEmits<{
  added: [id: string];
  cancel: [];
}>();

const { t } = useI18n();
</script>

<template>
  <div class="ap">
    <div class="ap-top">
      <div class="ap-head">
        <button type="button" class="ap-back" @click="emit('cancel')">
          <Icon name="arrow-left" size="sm" />
        </button>
        <span class="ap-title">{{ t('providers.addProvider') }}</span>
      </div>
    </div>

    <ProviderForm
      mode="add"
      @added="emit('added', $event)"
      @cancel="emit('cancel')"
    />
  </div>
</template>

<style scoped>
.ap {
  display: flex;
  flex-direction: column;
  animation: ap-enter var(--duration-base) var(--ease-out);
}
@keyframes ap-enter {
  from { opacity: 0; transform: translateY(4px); }
  to { opacity: 1; transform: translateY(0); }
}

.ap-head {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  margin-bottom: var(--space-3);
}
.ap-top {
  position: sticky;
  top: calc(-1 * var(--space-2));
  z-index: 5;
  margin: calc(-1 * var(--space-2)) 0 0;
  padding-top: var(--space-2);
  background: var(--color-bg);
  border-bottom: var(--p-hairline) solid var(--color-line);
}
.ap-back {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  margin-left: calc(-1 * var(--space-2));
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--color-text-muted);
  cursor: pointer;
}
.ap-back:hover { background: var(--color-hover); color: var(--color-text-strong); }
.ap-title {
  font-family: var(--font-ui);
  font-size: var(--text-lg);
  font-weight: var(--weight-medium);
  color: var(--color-text);
}
</style>
